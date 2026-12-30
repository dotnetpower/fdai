// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of the setup window that turns on one Defender plan in one subscription. logs.js owns the
// sign-in, the record and the buttons. A plan goes off again only when FDAI turned it on.
window.fdaiDefenderSetup = ({ T, esc, same, azure, refused, plan, asked }) => {
  const NAME = {
    AppServices: "App Service", Arm: "Resource Manager", StorageAccounts: "Storage", KeyVaults: "Key Vault", AI: T("AI 서비스", "AI services"),
    VirtualMachines: T("서버", "Servers"), CloudPosture: T("보안 상태 관리(CSPM)", "Security posture (CSPM)"), SqlServers: "Azure SQL",
    OpenSourceRelationalDatabases: "PostgreSQL · MySQL", SqlServerVirtualMachines: T("가상 머신의 SQL Server", "SQL Server on machines"),
    Containers: T("컨테이너", "Containers"), CosmosDbs: "Cosmos DB",
  };
  // What else happens in the subscription. The person should know it before the click.
  const ALSO = {
    VirtualMachines: T("Plan 2를 켭니다. Azure가 가상 머신에 Microsoft Defender for Endpoint 확장을 설치할 수 있습니다.", "This turns on Plan 2. Azure may install the Microsoft Defender for Endpoint extension on virtual machines."),
    Containers: T("Azure가 AKS 클러스터에 Defender 센서를 설치할 수 있습니다.", "Azure may install the Defender sensor in AKS clusters."),
    StorageAccounts: T("올린 파일의 악성 코드 검사는 따로 요금이 나와 켜지 않습니다. 필요하면 Azure Portal에서 켜세요.", "The malware scan of uploaded files is charged separately, so it stays off. Turn it on in the Azure portal if you need it."),
    SqlServerVirtualMachines: T("Azure가 SQL Server가 있는 가상 머신에 에이전트를 설치할 수 있습니다.", "Azure may install an agent on machines with SQL Server."),
  };
  const UNIT = {
    million_tokens: ["토큰 100만 개에", "per million tokens"], vcore: ["vCore마다 월", "per vCore a month"], hundred_ru: ["100 RU/s마다 월", "per 100 RU/s a month"],
    resource: ["리소스 1개에 월", "per resource a month"], subscription: ["구독마다 월", "per subscription a month"],
  };
  const chosen = NAME[asked.plan] ? asked.plan : "", name = NAME[chosen] || "";
  const usd = n => `$${Number(n).toLocaleString("en-US", { minimumFractionDigits: n % 1 ? 2 : 0, maximumFractionDigits: 2 })}`;
  const targets = () => (chosen ? plan().targets.filter(t => same(t.scope, asked.scope)) : []);
  const costOf = target => (target.plans || []).find(p => p.name === chosen);
  const price = c => { const [ko, en] = UNIT[c.unit] || UNIT.resource; return T(`${ko} ${usd(c.unit_usd)}`, `${usd(c.unit_usd)} ${en}`); };
  const known = c => c && (c.usd != null || c.unit_usd != null);
  const cost = c => (c.usd != null ? T(`월 ${usd(c.usd)}`, `${usd(c.usd)} a month`) : T(`쓰는 만큼: ${price(c)}`, `By use: ${price(c)}`));
  /** Days of a duration such as `P29DT4H`, rounded up. */
  const days = text => { const m = /^P(?:(\d+)D)?(?:T(.*))?$/.exec(text || ""); return m ? Number(m[1] || 0) + (/[1-9]/.test(m[2] || "") ? 1 : 0) : 0; };
  const isOn = read => read.body?.properties?.pricingTier === "Standard";

  async function inspect(target, undoing) {
    const path = `${target.path}/${chosen}`, read = await azure("GET", path);
    if (read.status !== 200) return { target, problem: refused(read) };
    const on = isOn(read), record = (target.records || []).find(r => r.plan === chosen && r.made);
    // Somebody may have turned it off and on again since. Then it is no longer the one of FDAI.
    const since = Date.parse(read.body.properties.enablementTime || ""), ours = on && !!record && !(since - record.turned_on_ms > 15 * 60e3);
    return { target, path, on, ours, mine: [], missing: on ? [] : ["plan"], other: on && !ours, days: days(read.body.properties.freeTrialRemainingTime), extras: [], undoing };
  }

  const line = (label, value) => `<dt>${label}</dt><dd>${value}</dd>`;
  function wrong([state]) {
    if (!state) return T("이미 켜져 있습니다. 바꿀 것이 없습니다.", "It is on already. There is nothing to change.");
    return known(costOf(state.target)) ? "" : T("예상 비용을 아직 계산하지 못해 켜지 않았습니다. 관제 서비스가 15분마다 계산합니다. 잠시 뒤 다시 여세요.", "The expected cost is not known yet, so nothing was turned on. The monitoring service calculates it every 15 minutes. Open this again in a while.");
  }
  function review([state]) {
    const c = costOf(state.target);
    return `<div class="ls-card"><div class="ls-line"><span>Defender · ${esc(name)}<small>${esc(state.target.name)}</small></span><em>${T("꺼짐 → 켜짐", "Off → On")}</em></div></div>
      <dl class="ls-facts" style="margin-top:16px">
      ${line(T("예상 비용", "Expected cost"), `<b>${esc(cost(c))}</b>${c.usd != null && c.unit === "resource" && c.units != null ? ` (${esc(T(`대상 ${c.units}개, ${price(c)}`, `${c.units} covered, ${price(c)}`))})` : ""}`)}
      ${line(T("무료 기간", "Free days"), state.days ? T(`${state.days}일 남음. 끝나면 자동으로 요금이 나옵니다.`, `${state.days} left. Charges then start by themselves.`) : T("없음. 켜면 바로 요금이 나옵니다.", "None. Charges start at once."))}
      ${ALSO[chosen] ? line(T("함께 일어나는 일", "What else happens"), ALSO[chosen]) : ""}
      ${line(T("계산 방법", "How it is calculated"), T("지금 있는 리소스가 한 달 내내 켜져 있다고 보고 정가를 곱했습니다. 리소스가 늘면 요금도 늘고, 실제 청구 금액과 다를 수 있습니다.", "The resources that exist now, running all month, at the list price. The cost grows with new resources, and the real bill can differ."))}
      ${line(T("그대로 두는 것", "Not touched"), T("다른 구독과 다른 요금제.", "Other subscriptions and other plans."))}</dl>`;
  }

  async function put(state, on) {
    const sent = await azure("PUT", state.path, on ? plan().bodies.on[chosen] : plan().bodies.off);
    if (sent.status >= 300) return refused(sent);
    const after = await azure("GET", state.path);
    if (after.status !== 200 || isOn(after) !== on) return "not_confirmed";
    state.extras = (after.body.properties.extensions || []).filter(e => /^true$/i.test(e.isEnabled)).map(e => e.name);
    return "";
  }

  return {
    title: chosen ? T(`Defender ${name} 요금제 켜기`, `Turn on Defender for ${name}`) : T("Defender 요금제 켜기", "Turn on a Defender plan"),
    role: T("구독의 소유자 또는 보안 관리자", "Owner or Security Admin on the subscription"),
    none: T("필수 관제의 Defender 요금제 목록에서 구독과 요금제를 골라 여세요.", "Open this from the list of Defender plans in the monitoring, for one subscription and one plan."),
    ownerOnly: T("콘솔 소유자만 요금제를 켤 수 있습니다.", "Only a Console Owner can turn on a plan."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. Azure Portal의 Defender for Cloud 환경 설정에서 켜세요.", "This Console has no Microsoft sign-in app. Turn the plan on in the Azure portal, under the environment settings of Defender for Cloud."),
    first: undoing => {
      const where = esc(targets()[0]?.name || "");
      return undoing ? T(`구독 ${where}에서 FDAI로 켠 요금제를 다시 끕니다. 끄면 이 요금제의 위협 탐지가 멈춥니다.`, `This turns off the plan again that was turned on with FDAI in the subscription ${where}. Its threat detection then stops.`)
        : T(`구독 ${where}에서 이 요금제 하나만 켭니다. 켜기 전에 예상 비용을 먼저 보여 줍니다.`, `This turns on this one plan in the subscription ${where}. You see the expected cost before anything is turned on.`);
    },
    facts: role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      ${line(T("필요한 역할", "Needed role"), esc(role))}
      ${line(T("되돌리기", "Undo"), T("FDAI로 켠 요금제만 다시 끌 수 있습니다. 끄면 그때부터 요금이 멈춥니다. 이미 나온 요금은 돌려받지 못하고, Azure가 설치한 에이전트는 남을 수 있습니다. 끌 때는 보호를 낮춘 변경이라 필수 관제가 알림을 보냅니다.", "Only a plan that was turned on with FDAI can be turned off here. Charges then stop, but are not paid back, and agents that Azure installed may stay. Turning a plan off lowers the protection, so the monitoring sends an alert."))}</dl>`,
    undoLead: T("요금제 1개를 끕니다. 아직 아무것도 바뀌지 않았습니다.", "One plan will be turned off. Nothing has changed yet."),
    undoNothing: T("FDAI로 켠 요금제가 아니거나 이미 꺼져 있습니다. 바꿀 것이 없습니다.", "This plan was not turned on with FDAI, or it is off already. There is nothing to change."),
    undoState: T("끌 요금제", "Will be turned off"),
    undoButton: T("요금제 끄기", "Turn the plan off"),
    undone: () => T("요금제를 끄고 Azure에서 다시 읽어 확인했습니다.", "The plan is off, as read back from Azure."),
    done: () => T("요금제를 켜고 Azure에서 다시 읽어 확인했습니다.", "The plan is on, as read back from Azure."),
    after: (undoing, [state]) => (undoing ? T("필수 관제가 보호를 낮춘 변경으로 알립니다. 직접 한 일이면 확인 처리하세요.", "The monitoring reports this as a change that lowers the protection. Acknowledge the alert if this was you.")
      : T("필수 관제 화면의 비용은 15분 안에 다시 계산됩니다.", "The cost on the monitoring screen is calculated again within 15 minutes.") + (state?.extras.length ? ` ${T("Azure가 함께 켠 기능", "Azure also turned on")}: ${esc(state.extras.join(", "))}.` : "")),
    targets, inspect, review, wrong, changes: () => true,
    turnOn: state => put(state, true), turnOff: state => put(state, false),
    lineName: state => `Defender · ${name} · ${state.target.name}`,
    details: list => list.map(s => ({ name: s.target.name, scope: s.target.scope, plan: chosen })),
  };
};
