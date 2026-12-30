// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The budget part of the setup window. logs.js owns the sign-in, the record and the buttons.
// Only the budget that FDAI names is made, changed or deleted. Budgets of others are only read.
window.fdaiBudgetSetup = ({ T, esc, same, azure, refused, plan }) => {
  // Azure takes at most five notifications for one budget.
  const STEPS = [["Forecasted", 50], ["Forecasted", 80], ["Forecasted", 100], ["Actual", 100]];
  const amounts = new Map();
  let people = null;

  const money = (amount, unit) => `${Number(amount).toLocaleString(undefined, { maximumFractionDigits: 2 })}${unit ? ` ${unit}` : ""}`;
  const contacts = budget => [...new Set(Object.values(budget?.properties?.notifications || {}).flatMap(n => n.contactEmails || []).map(m => m.toLowerCase()))].sort();
  /** A round number a little above last month, or "" when last month is not known. */
  function suggested(last) {
    if (!(last > 0)) return "";
    const wanted = last * 1.2, step = 10 ** Math.max(0, Math.floor(Math.log10(wanted)) - 1);
    return String(Math.ceil(wanted / step) * step);
  }

  async function lastMonth(target) {
    const read = await azure("POST", target.cost_path, plan().cost_question).catch(() => ({}));
    const columns = read.body?.properties?.columns || [], row = read.body?.properties?.rows?.[0];
    const cell = name => row?.[columns.findIndex(c => same(c.name, name))];
    return read.status === 200 && row ? { cost: Number(cell("Cost")), unit: cell("Currency") || "" } : { cost: null, unit: "" };
  }

  async function inspect(target, undoing) {
    const list = await azure("GET", target.path);
    if (list.status !== 200) return { target, problem: refused(list) };
    const all = list.body?.value || [], name = plan().setting_name;
    const ours = all.find(b => same(b.name, name));
    const last = undoing ? { cost: null, unit: "" } : await lastMonth(target);
    const before = ours?.properties.amount ?? null;
    if (!amounts.has(target.path)) amounts.set(target.path, before === null ? suggested(last.cost) : String(before));
    return {
      target, name, ours: !!ours, budget: ours, before, mine: [], missing: ["budget"], last: last.cost,
      unit: last.unit || all.map(b => b.properties?.currentSpend?.unit).find(Boolean) || "", others: all.filter(b => b !== ours).map(b => ({ name: b.name, amount: b.properties?.amount })),
    };
  }

  const mails = () => [...new Set(String(people || "").split(/[\s,;]+/).filter(Boolean).map(m => m.toLowerCase()))].sort();
  const amountOf = s => Number(String(amounts.get(s.target.path) ?? "").replace(/,/g, ""));
  const changes = s => !s.ours || amountOf(s) !== s.before || contacts(s.budget).join() !== mails().join();

  /** What is wrong with the entries, or "" when they can be used. */
  function wrong(chosen) {
    if (!chosen.length) return T("예산을 만들 구독을 고르세요.", "Pick a subscription.");
    if (chosen.some(s => !(amountOf(s) >= 1 && amountOf(s) <= 1e9))) return T("고른 구독마다 한 달 예산을 1 이상의 숫자로 적으세요.", "Enter a monthly budget of 1 or more for each picked subscription.");
    if (!mails().length || mails().length > 20 || mails().some(m => !/^[^@\s"'<>]+@[^@\s"'<>]+\.[^@\s"'<>]+$/.test(m))) return T("알림을 받을 메일 주소를 1개에서 20개까지 바르게 적으세요.", "Enter 1 to 20 correct e-mail addresses for the alerts.");
    if (!chosen.some(changes)) return T("지금 예산과 같습니다. 바꿀 것이 없습니다.", "This equals the current budget. There is nothing to change.");
    return "";
  }

  const known = s => [
    s.ours ? T(`FDAI 예산 ${money(s.before, s.unit)}`, `FDAI budget ${money(s.before, s.unit)}`) : "",
    s.last === null ? T("지난달 비용을 읽지 못함", "Last month's cost not readable") : T(`지난달 비용 ${money(s.last, s.unit)}`, `Last month ${money(s.last, s.unit)}`),
    s.others.length ? T(`다른 예산 ${s.others.length}개 있음: ${s.others.slice(0, 3).map(b => b.name).join(", ")}`, `${s.others.length} other budget(s): ${s.others.slice(0, 3).map(b => b.name).join(", ")}`) : "",
  ].filter(Boolean).join(" · ");

  function form(states, picked, account) {
    if (people === null) people = states.map(s => contacts(s.budget)).find(c => c.length)?.join(", ") || (account.includes("@") ? account : "");
    const rows = states.map(s => s.problem
      ? `<div class="ls-line"><span>${esc(s.target.name)}</span><em class="bad">${T("확인하지 못함", "Not readable")}</em></div>`
      : `<div class="ls-line"><input type="checkbox" id="b${esc(s.target.path)}" data-pick="${esc(s.target.path)}"${picked.has(s.target.path) ? " checked" : ""}><span><label for="b${esc(s.target.path)}">${esc(s.target.name)}</label><small>${esc(known(s))}</small></span>
        <span class="ls-amount"><input inputmode="decimal" data-amount="${esc(s.target.path)}" value="${esc(amounts.get(s.target.path))}" aria-label="${esc(T(`${s.target.name}의 한 달 예산`, `Monthly budget of ${s.target.name}`))}"><small>${esc(s.unit || T("청구 통화", "Billing currency"))}</small></span></div>`).join("");
    return `<h2>${T("구독과 한 달 예산", "Subscriptions and monthly budgets")}</h2><div class="ls-card">${rows}</div>
      ${states.some(s => s.last > 0 && !s.ours) ? `<p>${T("처음 채워진 금액은 지난달 비용보다 20%쯤 높은 제안입니다. 회사에 맞게 바꾸세요.", "The first amount is a suggestion about 20% above last month. Change it to fit your company.")}</p>` : ""}
      <h2><label for="ls-people">${T("알림을 받을 메일 주소", "E-mail addresses for the alerts")}</label></h2><input id="ls-people" class="ls-text" data-people value="${esc(people)}" placeholder="ops@example.com, finance@example.com">`;
  }

  /** The exact changes, shown before the button that makes them. */
  function review(chosen) {
    const rows = chosen.filter(changes).map(s => `<div class="ls-line"><span>${esc(s.target.name)}<small>${esc(s.ours ? T(`지금 ${money(s.before, s.unit)}`, `Now ${money(s.before, s.unit)}`) : T(`예산 ${s.name}을 새로 만듦`, `New budget ${s.name}`))}</small></span><em>${esc(T(`한 달 ${money(amountOf(s), s.unit)}`, `${money(amountOf(s), s.unit)} a month`))}</em></div>`).join("");
    return `<div class="ls-card">${rows}</div><dl class="ls-facts" style="margin-top:16px">
      <dt>${T("알리는 때", "Alerts at")}</dt><dd>${T("이달 예상 비용이 예산의 50%, 80%, 100%에 이를 때, 실제 비용이 100%에 이를 때", "Expected cost of the month at 50%, 80% and 100% of the budget, and real cost at 100%")}</dd>
      <dt>${T("받는 사람", "Sent to")}</dt><dd>${esc(mails().join(", "))}</dd>
      <dt>${T("그대로 두는 것", "Not touched")}</dt><dd>${T("다른 예산과 리소스. 예산을 넘어도 리소스를 멈추지 않습니다.", "Other budgets and all resources. Nothing is stopped when the budget is passed.")}</dd></dl>`;
  }

  const facts = role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      <dt>${T("필요한 역할", "Needed role")}</dt><dd>${esc(role)}</dd>
      <dt>${T("비용", "Cost")}</dt><dd>${T("예산과 메일 알림에는 요금이 없습니다.", "Budgets and their e-mails are free.")}</dd>
      <dt>${T("늦는 시간", "Delay")}</dt><dd>${T("Azure가 비용을 모은 뒤 알리므로 하루쯤 늦을 수 있습니다. 갑자기 늘어난 비용은 필수 관제의 비용 급증 알림이 따로 봅니다.", "Azure alerts after it has collected the cost, which can take about a day. Sudden cost is watched separately by the cost spike check.")}</dd>
      <dt>${T("되돌리기", "Undo")}</dt><dd>${T("FDAI가 만든 예산만 지웁니다. 금액을 되돌리려면 이 창에서 전 금액을 다시 적으세요. 전 금액은 감사 기록에 남습니다.", "Only the budget that FDAI made is deleted. To go back to an earlier amount, enter it here again. The audit log keeps it.")}</dd></dl>`;

  async function turnOn(state) {
    const old = state.budget?.properties, today = new Date();
    const period = old?.timePeriod || { startDate: new Date(Date.UTC(today.getUTCFullYear(), today.getUTCMonth(), 1)).toISOString().replace(".000", "") };
    const path = `${state.target.path}/${state.name}`, amount = amountOf(state), to = mails();
    const notifications = Object.fromEntries(STEPS.map(([kind, percent]) => [`${kind}_${percent}`, { enabled: true, operator: "GreaterThanOrEqualTo", threshold: percent, thresholdType: kind, contactEmails: to }]));
    // Azure refuses the change when somebody else changed the budget after it was read.
    const put = await azure("PUT", path, { ...(state.budget?.eTag ? { eTag: state.budget.eTag } : {}), properties: { category: "Cost", timeGrain: "Monthly", amount, timePeriod: period, notifications } });
    if (put.status >= 300) return refused(put);
    const after = await azure("GET", path);
    const on = after.status === 200 && after.body?.properties?.amount === amount && contacts(after.body).join() === to.join()
      && Object.values(after.body.properties.notifications || {}).filter(n => n.enabled).length === STEPS.length;
    return on ? "" : "not_confirmed";
  }

  async function turnOff(state) {
    const path = `${state.target.path}/${state.name}`, gone = await azure("DELETE", path);
    if (gone.status >= 300 && gone.status !== 404) return refused(gone);
    return (await azure("GET", path)).status === 404 ? "" : "not_confirmed";
  }

  return {
    title: T("구독 예산 알림 받기", "Receive budget alerts of subscriptions"),
    role: T("구독의 Cost Management 기여자", "Cost Management Contributor on the subscription"),
    ownerOnly: T("콘솔 소유자만 예산을 만들 수 있습니다.", "Only a Console Owner can set a budget."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. Azure 포털의 비용 관리에서 예산을 만드세요.", "This Console has no Microsoft sign-in app. Set the budget under Cost Management in the Azure portal."),
    first: undoing => (undoing
      ? T("FDAI가 만든 예산을 지웁니다. 다른 예산은 그대로 둡니다. 지우면 예산 알림 메일이 더 오지 않습니다.", "This deletes the budgets that FDAI made and keeps all others. Their e-mails then stop.")
      : T("구독마다 한 달 예산을 정하면, 넘을 것 같을 때와 넘었을 때 Azure가 메일로 알립니다. 이미 있는 예산은 바꾸지 않습니다.", "Set a monthly budget for each subscription, and Azure sends an e-mail when it is likely to be passed and when it is. Existing budgets are not changed.")),
    after: undoing => (undoing ? T("예산 알림 메일이 더 오지 않습니다.", "No more budget e-mails will be sent.") : T("비용이 기준에 이르면 Azure가 메일을 보냅니다. 메일은 azure-noreply@microsoft.com에서 옵니다.", "Azure sends an e-mail when the cost reaches a step. It comes from azure-noreply@microsoft.com.")),
    inspect, form, review, facts, wrong, changes, turnOn, turnOff, money,
    set: data => { if ("people" in data) people = data.value; else amounts.set(data.amount, data.value); },
    /** For the audit log: the amounts before and after, without the e-mail addresses. */
    details: (chosen, undoing) => chosen.map(s => ({ name: s.target.name, amount_before: s.before, amount: undoing ? null : amountOf(s), unit: s.unit })),
  };
};
