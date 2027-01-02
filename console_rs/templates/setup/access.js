// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of the setup window that gives or takes back a permission of a managed identity of FDAI, with
// the Azure sign-in of the person. The Console writes the exact assignments, and this page sends them as
// they are. FDAI itself has no right to change permissions.
window.fdaiAccessSetup = ({ T, esc, same, azure, own, refused, plan, asked }) => {
  const one = asked.plan;
  const words = pair => T(pair?.ko || "", pair?.en || "");
  const rows = undoing => plan().targets.filter(t => t.change === (undoing ? "revoke" : "grant"));
  let taking = false;
  // For how long. 0 means until somebody takes it back.
  let hours = 0;
  const TIMES = [[0, T("계속", "Until taken back")], [8, T("8시간", "8 hours")], [24, T("하루", "1 day")], [168, T("1주일", "1 week")]];
  const timeOf = h => TIMES.find(([value]) => value === h)[1];
  // A role for a change can end with that change. The window then waits for it, so this is for one target.
  const once = () => (one && !taking && targets()[0]?.once_hours) || 0;
  const times = () => (once() ? [[once(), T("이번 변경이 끝날 때까지", "Until this change has ended")], ...TIMES] : TIMES);
  const isOnce = () => hours > 0 && hours === once();
  let timePicked = false;
  const targets = () => { const all = rows(taking); return one ? all.filter(t => t.key === one) : all; };
  const roleOf = a => String(a?.properties?.roleDefinitionId || "").split("/").pop();
  const pause = () => new Promise(done => setTimeout(done, plan().poll_ms || 2000));

  // What the person may do on a scope. Azure answers with the actions of each of their roles there, also those of a group.
  const KNOWN = { owner: T("소유자", "Owner"), access: T("사용자 액세스 관리자", "User Access Administrator"), roles: T("역할 기반 액세스 제어 관리자", "Role Based Access Control Administrator"), change: T("기여자", "Contributor"), read: T("읽기 권한만 있음", "Read only"), none: T("역할 없음", "No role") };
  const WRITE = "microsoft.authorization/roleassignments/write";
  const fits = (pattern, action) => new RegExp(`^${String(pattern).toLowerCase().split("*").map(part => part.replace(/[.\\/]/g, "\\$&")).join(".*")}$`).test(action);
  const may = (right, action) => (right.actions || []).some(p => fits(p, action)) && !(right.notActions || []).some(p => fits(p, action));
  function standing(rights) {
    const any = action => rights.some(right => may(right, action));
    const gives = any(WRITE);
    const everything = rights.some(right => may(right, WRITE) && may(right, "microsoft.compute/virtualmachines/write"));
    const name = everything ? "owner" : gives ? (any("microsoft.authorization/roledefinitions/write") ? "access" : "roles") : any("microsoft.compute/virtualmachines/write") ? "change" : rights.length ? "read" : "none";
    return { gives, name: KNOWN[name] };
  }
  const known = new Map();
  function mine(target) {
    if (!target.own_rights) return null;
    if (!known.has(target.own_rights)) known.set(target.own_rights, (async () => {
      const read = await azure("GET", target.own_rights).catch(() => null);
      // Without an answer nothing is claimed, and the change itself shows whether it is allowed.
      if (read?.status !== 200 || !Array.isArray(read.body?.value)) return null;
      const now = standing(read.body.value);
      if (now.gives) return now;
      const later = await azure("GET", target.own_eligible, null, target.own_eligible_query).catch(() => null);
      const role = (later?.status === 200 ? later.body?.value || [] : []).map(one => one.properties?.expandedProperties?.roleDefinition?.displayName).find(name => ["Owner", "User Access Administrator", "Role Based Access Control Administrator"].includes(name));
      return { ...now, later: role || "" };
    })());
    return known.get(target.own_rights);
  }

  // Azure is asked again, because the list of FDAI can be an hour old.
  async function inspect(target, undoing) {
    if (undoing) {
      if (target.blocked) return { target, problem: target.reason === "wide" ? "access_only_one" : "access_needed" };
      const [part] = target.parts, read = await azure("GET", part.path);
      if (read.status === 404) return { target, ours: false, mine: [], missing: [] };
      if (read.status !== 200) return { target, problem: refused(read) };
      const now = read.body?.properties || {};
      const ours = same(now.principalId, part.principal) && same(roleOf(read.body), target.role_id) && same(now.scope, target.scope);
      return ours ? { target, ours, mine: [], missing: [] } : { target, problem: "access_changed" };
    }
    const own = await mine(target);
    const missing = [];
    for (const part of target.parts) {
      const read = await azure("GET", part.list_path, null, part.list_query);
      if (read.status !== 200) return { target, problem: refused(read) };
      if (!(read.body?.value || []).some(a => same(roleOf(a), target.role_id))) missing.push(part);
    }
    return { target, ours: false, mine: missing.length ? [] : ["role"], missing, own };
  }
  const barred = s => !!s.own && !s.own.gives && s.missing?.length > 0;
  const PIM = "https://portal.azure.com/#view/Microsoft_Azure_PIMCommon/ActivationMenuBlade/~/azurerbac";
  const ownLine = s => (s.own ? `${T("내 역할", "My role")}: ${s.own.name}${s.own.later ? T(` · ${s.own.later} 역할을 켤 수 있음`, ` · ${s.own.later} can be switched on`) : ""}` : "");
  const pimHint = list => (list.some(s => barred(s) && s.own.later) ? `<p>${T("켤 수 있는 역할이 있습니다.", "You have a role that can be switched on.")} <a href="${PIM}" target="_blank" rel="noopener">${T("Azure에서 역할 켜기", "Switch the role on in Azure")}</a> ${T("켠 뒤 이 창을 새로 고치세요.", "Then reload this window.")}</p>` : "");

  // Azure ends the role by itself when the directory has Privileged Identity Management. Returns "" when it did
  // take the request, and "no_licence" when this directory cannot do that.
  async function forSomeTime(part) {
    const body = structuredClone(part.timed_body);
    body.properties.scheduleInfo.expiration.duration = `PT${hours}H`;
    const put = await azure("PUT", `${part.timed_path}/${crypto.randomUUID()}`, body, part.timed_query);
    return put.status < 300 || put.body?.error?.code === "RoleAssignmentExists" ? "" : refused(put);
  }
  async function turnOn(state) {
    state.hours = hours;
    state.reminds = false;
    for (const part of state.missing) {
      if (isOnce()) state.reminds = true;
      else if (hours) {
        const problem = await forSomeTime(part);
        if (!problem) continue;
        if (problem !== "no_licence") return problem;
        state.reminds = true;
      }
      const put = await azure("PUT", part.path, part.body);
      const exists = put.status === 409 && put.body?.error?.code === "RoleAssignmentExists";
      if (put.status >= 300 && !exists) return refused(put);
    }
    // A new permission can take a few seconds to show up.
    for (let i = 0; i < 10; i += 1) {
      const now = await inspect(state.target, false);
      if (!now.problem && !now.missing.length) return "";
      await pause();
    }
    return "not_confirmed";
  }

  async function turnOff(state) {
    const [part] = state.target.parts, gone = await azure("DELETE", part.path);
    if (gone.status >= 300 && gone.status !== 404) return refused(gone);
    for (let i = 0; i < 10; i += 1) {
      if ((await azure("GET", part.path)).status === 404) return "";
      await pause();
    }
    return "not_confirmed";
  }

  const line = (label, value) => `<dt>${label}</dt><dd>${value}</dd>`;
  const detail = t => `${words(t.place)} · ${t.name}${t.parts.length > 1 ? T(` 등 ${t.parts.length}개`, ` and ${t.parts.length - 1} more`) : ""}`;
  function form(states, picked) {
    return `<h2>${T("줄 권한", "Permissions to give")}</h2><div class="ls-card">${states.map(s => {
      const t = s.target;
      if (s.problem) return `<div class="ls-line"><span>${esc(t.role)}<small>${esc(detail(t))}</small></span><em class="bad">${T("확인하지 못함", "Not readable")}</em></div>`;
      const has = !s.missing.length, no = barred(s);
      return `<label class="ls-line"><input type="checkbox" data-pick="${esc(t.path)}"${picked.has(t.path) && !no ? " checked" : ""}${has || no ? " disabled" : ""}><span>${esc(t.role)}<small>${esc(detail(t))}</small><small>${esc(words(t.effect))}</small>${has || !s.own ? "" : `<small>${esc(ownLine(s))}</small>`}</span>${no ? `<em>${T("줄 수 없음", "Not allowed")}</em>` : has ? `<em class="ok">${T("이미 있음", "Already there")}</em>` : ""}</label>`;
    }).join("")}</div>${pimHint(states)}${states.some(barred) ? `<p>${T("줄 수 없는 권한은 아래 명령을 그 범위의 소유자에게 보내세요.", "For a permission that you cannot give, send the command below to an Owner of that scope.")}</p><pre>${esc(states.filter(barred).map(s => s.target.command).join("\n"))}</pre><button type="button" class="ls-copy" data-act="copyNext">${T("복사", "Copy")}</button>` : ""}`;
  }
  const changes = s => s.missing.length > 0 && !barred(s);
  const wrong = chosen => (chosen.some(changes) ? "" : one && chosen.some(barred) ? T(`본인의 역할(${chosen[0].own.name})로는 이 범위에서 권한을 줄 수 없습니다. `, `Your role (${chosen[0].own.name}) does not allow giving permissions on this scope. `) + (chosen[0].own.later ? T(`Azure의 PIM에서 ${chosen[0].own.later} 역할을 켠 뒤 다시 확인하세요.`, `Switch on the role ${chosen[0].own.later} in PIM in Azure and check again.`) : T("아래 명령을 그 범위의 소유자에게 보내세요.", "Send the command below to an Owner of that scope.")) : one ? T("Azure에 이미 있는 권한입니다. 바꿀 것이 없습니다. 화면에는 다음 수집 뒤에 반영됩니다.", "Azure has this permission already. There is nothing to change. The screen follows after the next reading.") : T("줄 권한을 고르세요.", "Pick a permission."));
  const reviewOf = list => {
    if (!timePicked && once()) hours = once();
    return review(list);
  };
  const review = chosen => `<div class="ls-card">${chosen.filter(changes).map(({ target: t }) => `<div class="ls-line"><span>${esc(t.role)}<small>${esc(detail(t))}</small></span><em>${T("없음 → 있음", "Missing → Given")}</em></div>`).join("")}</div>
    <h2>${T("기간", "For how long")}</h2><select data-hours aria-label="${T("기간", "For how long")}">${times().map(([value, text]) => `<option value="${value}"${value === hours ? " selected" : ""}>${text}</option>`).join("")}</select>
    ${once() ? `<p>${T("'이번 변경이 끝날 때까지'를 고르면 이 창이 변경을 기다렸다가 끝나는 대로 권한을 회수합니다. 그때까지 창을 열어 두세요. 먼저 닫으면 4시간 뒤 소유자에게 회수하라고 알립니다.", "With 'Until this change has ended', this window waits for the change and then takes the permission back. Keep it open until then. If you close it before, the Owners are told after 4 hours to take it back.")}</p>` : ""}
    <p>${T("기간을 정하면 끝날 때 Azure가 권한을 없앱니다. 이 기능(PIM)이 없는 테넌트에서는 그때 소유자에게 회수하라고 알립니다.", "With a time, Azure removes the permission at its end. In a directory without that function (PIM), the Owners are told to take it back then.")}</p>
    <dl class="ls-facts" style="margin-top:16px">
    ${line(T("지금 안 되는 일", "What does not work now"), esc([...new Set(chosen.map(s => words(s.target.effect)))].join(" ")))}
    ${chosen.some(s => s.own) ? line(T("내 역할", "My role"), esc([...new Set(chosen.map(s => s.own?.name).filter(Boolean))].join(", "))) : ""}
    ${line(T("그대로 두는 것", "Not touched"), T("다른 계정과 다른 권한.", "Other accounts and other permissions."))}</dl>`;

  return {
    title: T("FDAI에 Azure 권한 주기", "Give FDAI a permission in Azure"),
    undoTitle: T("FDAI의 Azure 권한 회수", "Take back a permission of FDAI"),
    role: T("권한을 바꾸는 범위의 소유자, 사용자 액세스 관리자 또는 역할 기반 액세스 제어 관리자", "Owner, User Access Administrator or Role Based Access Control Administrator on the scope of the permission"),
    none: T("줄 권한이나 회수할 권한이 없습니다. 이미 처리되었을 수 있습니다.", "There is no permission to give or take back. It may be done already."),
    ownerOnly: T("콘솔 소유자만 권한을 주거나 회수할 수 있습니다.", "Only a Console Owner can give or take back a permission."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없습니다. 아래 명령을 쓰세요.", "This Console has no Microsoft sign-in app. Use the command below."),
    first: undoing => (undoing ? T("고른 권한만 회수합니다. 회수하기 전에 무엇이 달라지는지 먼저 보여 줍니다.", "This takes back only the permission you pick. You see what changes first.")
      : T("FDAI의 관리 ID에 부족한 권한을 필요한 범위에만 줍니다. 콘솔은 권한을 바꿀 수 없으므로 지금 로그인하는 본인의 Azure 권한으로 처리합니다.", "This gives a managed identity of FDAI the missing permission, only where it is needed. The Console cannot change permissions, so your own Azure permission is used.")),
    facts: role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      ${line(T("필요한 역할", "Needed role"), esc(role))}
      ${line(T("기록", "Record"), T("누가 언제 어떤 권한을 바꿨는지 감사 기록에 남습니다.", "The audit log keeps who changed which permission and when."))}
      ${line(T("걸리는 시간", "How long it takes"), T("Azure가 새 권한을 적용하는 데 보통 몇 분, 길면 10분쯤 걸립니다.", "Azure usually needs some minutes to apply a change, at most about 10."))}
      ${line(T("되돌리기", "Undo"), T("준 권한은 배포 계정 화면에서 회수할 수 있고, 회수한 권한은 다시 줄 수 있습니다.", "A permission that was given can be taken back on the screen of the deployment accounts, and the other way round."))}</dl>`,
    undoLead: T("고른 권한을 회수합니다. 아직 아무것도 바뀌지 않았습니다.", "The picked permission will be taken back. Nothing has changed yet."),
    undoNothing: T("이미 회수된 권한입니다. 바꿀 것이 없습니다.", "This permission is gone already. There is nothing to change."),
    undoState: T("회수할 권한", "Will be taken back"),
    undoButton: T("권한 회수", "Take back"),
    undone: n => T(`권한 ${n}개를 회수하고 Azure에서 다시 읽어 확인했습니다.`, `${n} permission(s) taken back, as read back from Azure.`),
    done: n => T(`권한 ${n}개를 주고 Azure에서 다시 읽어 확인했습니다.`, `${n} permission(s) given, as read back from Azure.`),
    after: (undoing, fine) => (!undoing && hours && !isOnce() ? (fine.some(s => s.reminds)
      ? T(`이 테넌트에서는 Azure가 권한을 저절로 없애지 못합니다. ${timeOf(hours)} 뒤 소유자의 알림에 회수하라고 나옵니다. `, `Azure cannot end a permission by itself in this directory. The Owners are told to take it back: ${timeOf(hours)}. `)
      : T(`${timeOf(hours)} 뒤에 Azure가 이 권한을 없앱니다. `, `Azure removes it by itself: ${timeOf(hours)}. `)) : "") + T("Azure가 적용하는 데 몇 분 걸릴 수 있습니다. 배포 계정 화면의 표는 다음 수집 뒤에 바뀝니다.", "Azure can need some minutes to apply it. The table of the deployment accounts changes after the next reading."),
    undoLine: s => `${detail(s.target)}. ${words(s.target.effect)}`,
    lineName: s => `${s.target.role} · ${detail(s.target)}`,
    // Everything that the installer wanted is picked. What a person took back or can lose is a choice.
    pick: (state, undoing) => !!one || (!undoing && state.target.reason !== "taken"),
    commands: undoing => { taking = undoing; return targets().filter(t => !t.blocked).map(t => t.command).join("\n"); },
    targets: undoing => { taking = undoing; return targets(); },
    form: one ? null : form,
    set: change => { timePicked = true; hours = times().some(([value]) => value === change.hours) ? change.hours : 0; },
    // The state of the change that this role was given for, as FDAI recorded it.
    waits: undoing => !undoing && isOnce(),
    change: (state, since) => own(`/change?scope=${encodeURIComponent(state.target.scope)}${since ? `&since=${since}` : ""}`),
    // The same assignment as a row that can be taken back, from the plan as it is now.
    given: state => plan().targets.find(t => t.change === "revoke" && state.target.parts.some(p => same(p.path, t.parts[0].path))),
    inspect, wrong, review: reviewOf, changes, turnOn, turnOff,
    details: list => list.map(s => ({ name: s.target.name.slice(0, 200), access: s.target.key, ...(s.hours ? { hours: s.hours, reminds: !!s.reminds } : {}) })),
  };
};
