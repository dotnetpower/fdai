// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of the setup window that assigns Azure Policy in a mode that only reports. The Console
// writes the exact assignments, and this page sends them as they are. Assignments of others are only read.
window.fdaiPolicySetup = ({ T, esc, same, azure, refused, plan }) => {
  const CHECK = {
    "storage-public": T("인터넷에 공개할 수 있는 저장소", "Storage that can be opened to the internet"),
    "storage-key": T("공유 키로 접근할 수 있는 저장소", "Storage that accepts shared keys"),
    "kv-purge": T("영구 삭제를 막지 않은 Key Vault", "Key Vaults without protection from permanent deletion"),
    "app-ftp": T("FTP 기본 인증을 허용한 웹 앱", "Web apps that accept basic sign-in for FTP"),
    "app-scm": T("배포 사이트(SCM) 기본 인증을 허용한 웹 앱", "Web apps that accept basic sign-in for the deployment site (SCM)"),
    "app-https": T("HTTPS를 강제하지 않은 웹 앱", "Web apps that do not require HTTPS"),
    "ai-key": T("키로 접근할 수 있는 AI 서비스", "AI services that accept keys"),
    "sql-public": T("인터넷에서 닿을 수 있는 Azure SQL", "Azure SQL that the internet can reach"),
    "pg-public": T("인터넷에서 닿을 수 있는 PostgreSQL", "PostgreSQL that the internet can reach"),
  };
  const BENCHMARK = "1f3afdf9-d0c9-4c3d-847f-89da613e70a8";
  const left = new Set();
  const all = () => plan().checks;
  const text = key => CHECK[key] || key;
  const effect = a => a?.properties?.parameters?.effect?.value;
  const idOf = path => String(path || "").split("/").pop().toLowerCase();
  const works = a => (a.properties?.enforcementMode || "Default") === "Default";
  const reports = (a, check) => works(a) && effect(a) === effect(check.body) && same(a.properties?.policyDefinitionId, check.body.properties.policyDefinitionId);

  async function inspect(target) {
    const list = await azure("GET", target.path, null, plan().list_query);
    if (list.status !== 200) return { target, problem: refused(list) };
    const found = list.body?.value || [], here = found.filter(a => same(a.id, `${target.path}/${a.name}`));
    const own = all().filter(c => here.some(a => same(a.name, c.name)));
    const benchmark = found.some(a => idOf(a.properties?.policyDefinitionId) === BENCHMARK && works(a));
    const others = found.filter(a => !own.some(c => same(a.name, c.name)) && works(a) && !same(effect(a), "Disabled"));
    const seen = c => (benchmark && c.in_benchmark) || others.some(a => same(a.properties?.policyDefinitionId, c.body.properties.policyDefinitionId));
    const on = own.filter(c => here.some(a => same(a.name, c.name) && reports(a, c)));
    const covered = all().filter(c => !own.includes(c) && seen(c));
    return { target, ours: own.length > 0, own, covered, benchmark, mine: on.map(c => c.key), other: covered.length > 0, missing: all().filter(c => !on.includes(c) && !covered.includes(c)) };
  }

  const wanted = s => s.missing.filter(c => !left.has(c.key));
  const count = n => T(`${n}개`, `${n}`);
  const names = list => list.map(c => text(c.key)).join(", ");
  function known(s) {
    return [
      s.mine.length ? T(`FDAI가 켠 점검 ${s.mine.length}개`, `${count(s.mine.length)} turned on by FDAI`) : "",
      s.benchmark ? T(`Microsoft 클라우드 보안 벤치마크가 이미 보는 점검 ${s.covered.length}개`, `${count(s.covered.length)} already covered by the Microsoft cloud security benchmark`) : s.covered.length ? T(`다른 할당이 이미 보는 점검 ${s.covered.length}개`, `${count(s.covered.length)} already covered by other assignments`) : "",
      s.missing.length ? T(`새로 켤 수 있는 점검 ${s.missing.length}개`, `${count(s.missing.length)} can be turned on`) : T("더 켤 것 없음", "Nothing left to turn on"),
    ].filter(Boolean).join(" · ");
  }
  function form(states, picked) {
    const checks = all().map(c => `<label class="ls-line"><input type="checkbox" data-policy="${esc(c.key)}"${left.has(c.key) ? "" : " checked"}><span>${esc(text(c.key))}</span></label>`).join("");
    const rows = states.map(s => (s.problem ? `<div class="ls-line"><span>${esc(s.target.name)}</span><em class="bad">${T("확인하지 못함", "Not readable")}</em></div>`
      : `<label class="ls-line"><input type="checkbox" data-pick="${esc(s.target.path)}"${picked.has(s.target.path) ? " checked" : ""}${s.missing.length ? "" : " disabled"}><span>${esc(s.target.name)}<small>${esc(known(s))}</small></span></label>`)).join("");
    return `<h2>${T("구독", "Subscriptions")}</h2><div class="ls-card">${rows}</div><h2>${T("찾을 것", "What to look for")}</h2><div class="ls-card">${checks}</div>`;
  }
  function wrong(chosen) {
    if (!chosen.length) return T("점검할 구독을 고르세요.", "Pick a subscription.");
    if (left.size === all().length) return T("찾을 것을 하나 이상 고르세요.", "Pick at least one thing to look for.");
    return chosen.some(changes) ? "" : T("고른 점검은 이미 켜져 있습니다. 바꿀 것이 없습니다.", "The picked checks are on already. There is nothing to change.");
  }
  const changes = s => wanted(s).length > 0;
  const line = (label, value) => `<dt>${label}</dt><dd>${value}</dd>`;
  const review = chosen => `<div class="ls-card">${chosen.filter(changes).map(s => `<div class="ls-line"><span>${esc(s.target.name)}<small>${esc(names(wanted(s)))}</small></span><em>${T(`정책 할당 ${wanted(s).length}개`, `${wanted(s).length} new assignment(s)`)}</em></div>`).join("")}</div>
    <dl class="ls-facts" style="margin-top:16px">
    ${line(T("하는 일", "What it does"), T("기준에 맞지 않는 리소스를 표시만 합니다.", "It only marks resources that do not meet the rule."))}
    ${line(T("하지 않는 일", "What it never does"), T("배포를 막지 않고, 리소스를 고치거나 지우지 않습니다.", "It does not block a deployment, and does not change or delete a resource."))}
    ${line(T("그대로 두는 것", "Not touched"), T("이미 있는 정책 할당.", "Existing policy assignments."))}</dl>`;

  async function remove(state, list) {
    for (const check of list) {
      const path = `${state.target.path}/${check.name}`, gone = await azure("DELETE", path);
      if (gone.status >= 300 && gone.status !== 404) return refused(gone);
      if ((await azure("GET", path)).status !== 404) return "not_confirmed";
    }
    return "";
  }
  // All checks of a subscription, or none of them.
  async function turnOn(state) {
    const made = [];
    for (const check of wanted(state)) {
      const path = `${state.target.path}/${check.name}`;
      const put = await azure("PUT", path, check.body).catch(e => ({ status: 599, body: { code: e.code } }));
      if (put.status < 300 && !state.own.includes(check)) made.push(check);
      const after = put.status < 300 ? await azure("GET", path).catch(() => ({})) : null;
      if (!after || after.status !== 200 || !reports(after.body, check)) {
        const kept = await remove(state, made).catch(() => "failed");
        return after ? "not_confirmed" : kept ? "policy_partly" : refused(put);
      }
    }
    return "";
  }

  return {
    title: T("Azure Policy로 위험한 설정 찾기", "Find risky settings with Azure Policy"),
    role: T("구독의 리소스 정책 기여자, 보안 관리자 또는 소유자", "Resource Policy Contributor, Security Admin or Owner on the subscription"),
    ownerOnly: T("콘솔 소유자만 정책을 켤 수 있습니다.", "Only a Console Owner can turn on policies."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. Azure Portal의 정책에서 할당하세요.", "This Console has no Microsoft sign-in app. Assign the policies under Policy in the Azure portal."),
    first: undoing => (undoing ? T("FDAI가 만든 정책 할당만 지웁니다. 다른 정책은 그대로 둡니다. 리소스는 바뀌지 않습니다.", "This deletes only the policy assignments that FDAI made and keeps all others. No resource changes.")
      : T("Azure에 기본으로 있는 정책으로 위험한 설정을 찾습니다. 위반을 보여 주기만 하고, 배포를 막거나 리소스를 고치지 않습니다.", "This finds risky settings with policies that are built into Azure. It only shows violations. It does not block a deployment or change a resource.")),
    facts: role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      ${line(T("필요한 역할", "Needed role"), esc(role))}
      ${line(T("비용", "Cost"), T("없습니다.", "None."))}
      ${line(T("걸리는 시간", "How long it takes"), T("Azure가 보통 30분쯤 뒤에 첫 결과를 내고, 그 뒤로 하루에 한 번 다시 확인합니다.", "Azure usually has the first results after about 30 minutes, and checks again once a day."))}
      ${line(T("알림", "Alerts"), T("필수 관제가 정책 변경을 알릴 수 있습니다. 직접 한 일이면 확인 처리하세요.", "The monitoring may report the change of policies. Acknowledge the alert if this was you."))}
      ${line(T("되돌리기", "Undo"), T("FDAI가 만든 할당만 지웁니다.", "Only the assignments that FDAI made are deleted."))}</dl>`,
    undone: n => T(`구독 ${n}개에서 정책 할당을 지웠습니다.`, `The policy assignments were deleted in ${n} subscription(s).`),
    done: n => T(`구독 ${n}개에 정책을 할당하고 Azure에서 다시 읽어 확인했습니다.`, `The policies were assigned in ${n} subscription(s) and read back from Azure.`),
    after: undoing => (undoing ? T("이 정책의 위반은 더 나오지 않습니다.", "Violations of these policies no longer appear.") : T("보통 30분쯤 뒤부터 운영 규칙 화면에 위반이 나타납니다. 하나도 나오지 않으면 위반이 없는 것입니다.", "Violations appear on the operating rules screen, usually after about 30 minutes. If none appear, there are none.")),
    undoLine: s => names(s.own),
    pickAll: true,
    inspect, form, wrong, review, changes, turnOn, turnOff: state => remove(state, state.own),
    set: data => { if (data.checked) left.delete(data.policy); else left.add(data.policy); },
    details: (chosen, undoing) => chosen.map(s => ({ name: s.target.name, checks: (undoing ? s.own : wanted(s)).map(c => c.key) })),
  };
};
