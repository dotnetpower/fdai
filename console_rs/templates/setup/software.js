// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of the setup window that reads the list of installed software of a virtual machine or a web app,
// with the Azure sign-in of the person. The Console writes the script, and this page sends it as it is and
// hands the printed list back. FDAI itself may not run anything in a machine.
window.fdaiSoftwareSetup = ({ T, esc, azure, own, refused, plan, asked }) => {
  const one = asked.plan;
  const targets = () => (one ? plan().targets.filter(t => t.key === one) : plan().targets);
  const pause = () => new Promise(done => setTimeout(done, plan().poll_ms || 3000));
  const PART = 3600;
  const isVm = t => t.kind === "vm";
  const KNOWN = ["no_permission", "vm_stopped", "vm_busy", "vm_agent", "not_supported", "timeout"];

  const reason = (target, answer) => {
    const code = answer.body?.error?.code || "", text = answer.body?.error?.message || "";
    if (/in progress/i.test(text) || (answer.status === 409 && /conflict/i.test(code) && !/running|power|deallocat|stopped/i.test(text))) return "vm_busy";
    if (answer.status === 409 || /not running|deallocated|is stopped/i.test(text)) return "vm_stopped";
    if (/agent/i.test(`${code} ${text}`)) return "vm_agent";
    if (!isVm(target) && (answer.status === 404 || answer.status === 400 || answer.status === 405)) return "not_supported";
    return refused(answer);
  };

  // Azure is asked again, because the list of FDAI can be an hour old. With very many machines it is not.
  async function inspect(target) {
    const ready = { target, ours: false, mine: [], missing: ["read"] };
    if (!target.running) return { target, problem: "vm_stopped" };
    if (targets().length > 60) return ready;
    const now = await azure("GET", target.path);
    if (now.status !== 200) return { target, problem: refused(now) };
    if (!isVm(target)) return ready;
    const view = now.body?.properties?.instanceView || {};
    const has = (list, code) => (list || []).some(s => String(s.code).toLowerCase() === code);
    if (view.statuses && !has(view.statuses, "powerstate/running")) return { target, problem: "vm_stopped" };
    if (view.vmAgent && !has(view.vmAgent.statuses, "provisioningstate/succeeded")) return { target, problem: "vm_agent" };
    return ready;
  }

  // Runs one part of the script and waits for what it printed.
  async function part(target, body) {
    let answer = await azure("POST", `${target.path}/runCommand`, body);
    for (let i = 0; i < 400 && answer.status < 300; i += 1) {
      const values = answer.body?.properties?.output?.value || answer.body?.value;
      if (values) return { text: values.map(v => v.message || "").join("\n") };
      if (/failed|canceled/i.test(answer.body?.status || "")) return { problem: reason(target, { status: 500, body: answer.body }) };
      const at = answer.progress ? new URL(answer.progress) : part.at;
      if (!at || at.origin !== "https://management.azure.com") return { problem: "not_readable" };
      part.at = at;
      await pause();
      answer = await azure("GET", at.pathname, null, at.search.slice(1));
      if (!answer.progress) answer.progress = at.href;
    }
    return { problem: answer.status < 300 ? "timeout" : reason(target, answer) };
  }

  async function readMachine(target) {
    const [first, next] = plan().bodies.vm[target.os];
    let packed = "";
    for (let page = 1, size = 1; (page - 1) * PART < size && page <= 400; page += 1) {
      const number = target.os === "windows" ? `$page = ${page}` : `PAGE=${page}`;
      const got = await part(target, page === 1 ? first : { ...next, script: [number, ...next.script.slice(1)] });
      if (got.problem) return got;
      const found = got.text.replace(/[\r\n]/g, "").match(/FDAI (\d+) (\d+) ([A-Za-z0-9+/=]*) IADF/);
      if (!found || Number(found[1]) !== page || !Number(found[2])) return { problem: "not_readable" };
      size = Number(found[2]);
      packed += found[3];
    }
    return { packed };
  }

  async function readApp(target) {
    const answer = await azure("POST", `${target.path}/extensions/api/command`, plan().bodies.app[target.os]);
    if (answer.status >= 300) return { problem: reason(target, answer) };
    const result = answer.body?.properties || answer.body || {};
    const packed = String(result.Output || "").trim();
    return /^[A-Za-z0-9+/=]+$/.test(packed) ? { packed } : { problem: "not_readable" };
  }

  async function turnOn(state) {
    const target = state.target;
    const got = await (isVm(target) ? readMachine(target) : readApp(target)).catch(e => ({ problem: e.code || "azure_not_reached" }));
    if (got.problem) {
      const failure = got.problem === "no_role" ? "no_permission" : KNOWN.includes(got.problem) ? got.problem : "not_readable";
      await own("/result", { key: target.key, failure }).catch(() => null);
      return got.problem;
    }
    state.found = await own("/result", { key: target.key, listing: got.packed });
    return "";
  }

  const line = (label, value) => `<dt>${label}</dt><dd>${value}</dd>`;
  const kindOf = t => [isVm(t) ? T("가상 머신", "Virtual machine") : T("App Service", "App Service"), t.os === "windows" ? "Windows" : "Linux"].join(" · ");
  const where = t => [t.subscription, t.group].filter(Boolean).join(" · ");
  const lastRead = t => (t.read_at ? T(`마지막으로 읽은 날: ${String(t.read_at).slice(0, 10)}`, `Last read: ${String(t.read_at).slice(0, 10)}`) : T("아직 읽지 않음", "Never read"));
  const PROBLEM = { vm_stopped: T("꺼져 있음", "Not running"), vm_agent: T("에이전트 없음", "No agent"), no_role: T("역할 없음", "No role") };
  const form = (states, picked) => `<h2>${T("읽을 대상", "What to read")}</h2><div class="ls-card">${states.map(({ target: t, problem }) => {
    const text = `<span>${esc(t.name)}<small>${esc(kindOf(t))} · ${esc(where(t))}</small><small>${esc(lastRead(t))}</small></span>`;
    return problem ? `<div class="ls-line">${text}<em class="bad">${esc(PROBLEM[problem] || T("확인하지 못함", "Not readable"))}</em></div>`
      : `<label class="ls-line"><input type="checkbox" data-pick="${esc(t.path)}"${picked.has(t.path) ? " checked" : ""}>${text}</label>`;
  }).join("")}</div>`;
  const review = chosen => `<div class="ls-card">${chosen.map(({ target: t }) => `<div class="ls-line"><span>${esc(t.name)}<small>${esc(kindOf(t))} · ${esc(where(t))}</small></span><em>${T("소프트웨어 목록 읽기", "Read the software list")}</em></div>`).join("")}</div>
    <dl class="ls-facts" style="margin-top:16px">
    ${line(T("읽는 것", "What is read"), T("설치된 패키지와 라이브러리의 이름과 버전, 실행 중인 서비스와 IIS 사이트의 이름과 실행 파일 위치.", "Names and versions of installed packages and libraries, and the names and program paths of running services and IIS sites."))}
    ${line(T("읽지 않는 것", "What is not read"), T("파일의 내용, 설정값, 암호, 업무 데이터.", "The content of files, settings, passwords and business data."))}
    ${line(T("바뀌는 것", "What changes"), chosen.some(s => isVm(s.target)) ? T("없습니다. 목록은 임시 파일 하나에 잠시 두었다가 바로 지웁니다.", "Nothing. The list stays in one temporary file for a moment and is then deleted.") : T("없습니다.", "Nothing."))}</dl>
    ${plan().bodies ? `<details><summary>${T("실행할 스크립트 보기", "Show the script")}</summary><pre>${esc([...new Set(chosen.map(({ target: t }) => (isVm(t) ? plan().bodies.vm[t.os][0].script.join("\n") : plan().bodies.app[t.os].command)))].join("\n\n"))}</pre></details>` : ""}`;

  return {
    title: T("설치된 소프트웨어 읽기", "Read installed software"),
    role: T("가상 머신은 가상 머신 기여자, App Service는 웹 사이트 기여자", "Virtual Machine Contributor for a virtual machine, Website Contributor for App Service"),
    none: T("읽을 가상 머신이나 App Service가 없습니다.", "There is no virtual machine and no App Service to read."),
    ownerOnly: T("콘솔 소유자만 가상 머신이나 App Service 안을 읽도록 승인할 수 있습니다.", "Only a Console Owner can approve a look into a virtual machine or an App Service."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없어 이 기능을 쓸 수 없습니다.", "This Console has no Microsoft sign-in app, so this cannot be used."),
    first: () => T("알려진 취약점이 있는 소프트웨어를 찾기 위해, 고른 대상 안에서 설치된 소프트웨어의 이름과 버전을 한 번 읽습니다. FDAI에는 그럴 권한이 없으므로 지금 로그인하는 본인의 Azure 권한으로 처리합니다.", "To find software with known vulnerabilities, this reads the names and versions of the installed software once, inside the targets you pick. FDAI has no right to do that, so your own Azure permission is used."),
    facts: role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      ${line(T("필요한 역할", "Needed role"), esc(role))}
      ${line(T("승인 범위", "What you approve"), T("고른 대상을 이번에 한 번 읽는 것만 승인합니다. 다음에 다시 읽으려면 다시 승인해야 합니다. 새 취약점은 이미 읽은 목록과 매일 비교합니다.", "One reading of the targets you pick. Another reading needs another approval. New vulnerabilities are compared every day with the list that was read."))}
      ${line(T("걸리는 시간", "How long it takes"), T("가상 머신은 한 대에 보통 1~5분, App Service는 몇 초 걸립니다. 우선순위를 가장 낮게 두어 업무에 영향을 줄입니다.", "Usually one to five minutes for a virtual machine and some seconds for an App Service. It runs with the lowest priority."))}
      ${line(T("격리", "Isolation"), T("받은 목록은 권한과 네트워크가 없는 별도 프로세스에서만 풀고, 확인된 이름과 버전만 저장합니다.", "The list is unpacked only in a separate process without permissions and network. Only checked names and versions are stored."))}
      ${line(T("기록", "Record"), T("누가 언제 어떤 대상을 읽게 했는지 감사 기록에 남습니다.", "The audit log keeps who let which target be read and when."))}</dl>`,
    targets, inspect, turnOn, review,
    form: one ? null : form,
    changes: () => true,
    pick: () => !!one,
    wrong: chosen => (chosen.length ? "" : T("읽을 대상을 고르세요.", "Pick a target.")),
    lineName: s => s.target.name,
    details: list => list.map(s => ({ name: s.target.name.slice(0, 200), access: s.target.key })),
    done: n => T(`${n}개의 소프트웨어 목록을 읽었습니다.`, `The software list of ${n} target(s) was read.`),
    after: (_, fine) => `${T("찾은 결과는 취약점 화면에 나옵니다.", "The findings are on the vulnerability screen.")}</p><div class="ls-card">${fine.map(s => `<div class="ls-line"><span>${esc(s.target.name)}<small>${T(`소프트웨어 ${s.found?.packages ?? 0}개`, `${s.found?.packages ?? 0} software items`)}</small></span><em>${s.found?.compared ? T(`취약점 ${s.found.issues ?? 0}건`, `${s.found.issues ?? 0} vulnerabilities`) : T("비교 대기", "Not compared yet")}</em></div>`).join("")}</div><p>`,
  };
};
