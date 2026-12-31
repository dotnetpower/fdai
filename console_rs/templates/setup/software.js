// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The part of the setup window that reads the list of installed software of a virtual machine, a scale set or a web app,
// with the Azure sign-in of the person. The Console writes the script, and this page sends it as it is and
// hands the printed list back. FDAI itself may not run anything in a machine.
window.fdaiSoftwareSetup = ({ T, esc, azure, own, refused, plan, asked, record, step }) => {
  const one = asked.plan;
  const targets = () => (one ? plan().targets.filter(t => t.key === one) : plan().targets);
  const pause = () => new Promise(done => setTimeout(done, plan().poll_ms || 3000));
  const PART = 3600;
  // An answer of the Console with more instances takes long enough. The next run takes those that were not read.
  const MOST = 200;
  const isSet = t => t.kind === "set";
  const isVm = t => t.kind === "vm" || isSet(t);
  const KNOWN = ["no_permission", "vm_stopped", "vm_busy", "vm_agent", "not_supported", "timeout", "disk_locked", "copy_failed"];
  const keyOf = s => s.target.key + (s.copy ? "+disk" : "");

  const reason = (target, answer) => {
    const code = answer.body?.error?.code || "", text = answer.body?.error?.message || "";
    if (/in progress/i.test(text) || (answer.status === 409 && /conflict/i.test(code) && !/running|power|deallocat|stopped/i.test(text))) return "vm_busy";
    if (answer.status === 409 || /not running|deallocated|is stopped/i.test(text)) return "vm_stopped";
    if (/agent/i.test(`${code} ${text}`)) return "vm_agent";
    if (!isVm(target) && (answer.status === 404 || answer.status === 400 || answer.status === 405)) return "not_supported";
    return refused(answer);
  };

  const has = (list, code) => (list || []).some(s => String(s.code).toLowerCase() === code);

  // The Console adds the version itself. A page that asks Azure directly has to name it.
  const withState = (more = "") => (plan().cli_sign_in ? more : [`api-version=${plan().bodies.versions.vm}`, "$expand=instanceView", more].filter(Boolean).join("&"));
  const withGroup = () => (plan().cli_sign_in ? "" : `api-version=${plan().bodies.copy.group_version}`);
  const ofWeb = (more = "") => (plan().cli_sign_in ? "" : [`api-version=${plan().bodies.versions.web}`, more].filter(Boolean).join("&"));

  // The instances of a scale set that run now, with what keeps the others from being read.
  async function ofSet(target) {
    const found = [];
    for (let query = "", page = 0; page < 40; page += 1) {
      const now = await azure("GET", `${target.path}/virtualMachines`, null, withState(query));
      if (now.status !== 200) return { target, problem: refused(now) };
      found.push(...(now.body?.value || []));
      const next = now.body?.nextLink ? new URL(now.body.nextLink).searchParams.get("$skiptoken") : "";
      if (!next) break;
      query = `$skiptoken=${encodeURIComponent(next)}`;
    }
    const running = found.filter(vm => has(vm.properties?.instanceView?.statuses, "powerstate/running")).map(vm => String(vm.instanceId));
    if (!running.length) return { target, problem: "vm_stopped" };
    const known = new Set(target.read_instances || []);
    const order = running.filter(n => !known.has(n)).concat(running.filter(n => known.has(n)));
    return { target, ours: false, mine: [], missing: ["read"], instances: order.slice(0, MOST), rest: Math.max(0, order.length - MOST) };
  }

  // Azure is asked again, because the list of FDAI can be an hour old. With very many machines it is not.
  async function inspect(target) {
    if (undoing) {
      const now = await azure("GET", target.copy, null, withGroup());
      return now.status === 404 || (now.status === 200 && ours(now)) ? { target, copy: "left", ours: now.status === 200, mine: [], missing: [] } : { target, problem: refused(now) };
    }
    if (isSet(target) && target.running && targets().length <= 60) return ofSet(target);
    const ready = { target, ours: false, mine: [], missing: ["read"] };
    // A machine that is off, or whose agent is silent, is read from a copy of its disks. It is not started for that.
    const copied = why => (target.copy ? { ...ready, copy: why } : { target, problem: why });
    if (!target.running && (!isVm(target) || targets().length > 60)) return copied("vm_stopped");
    if (targets().length > 60) return ready;
    const now = await azure("GET", target.path, null, isVm(target) ? withState() : ofWeb());
    if (now.status !== 200) return { target, problem: refused(now) };
    if (!isVm(target)) return ready;
    const view = now.body?.properties?.instanceView || {};
    if (view.statuses ? !has(view.statuses, "powerstate/running") : !target.running) return copied("vm_stopped");
    if (view.vmAgent && !has(view.vmAgent.statuses, "provisioningstate/succeeded")) return copied("vm_agent");
    return ready;
  }

  // Runs one part of the script and waits for what it printed.
  async function part(target, body) {
    let answer = await azure("POST", `${target.path}/runCommand`, body), from = null;
    for (let i = 0; i < 400 && answer.status < 300; i += 1) {
      const values = answer.body?.properties?.output?.value || answer.body?.value;
      if (values) return { text: values.map(v => v.message || "").join("\n") };
      if (/failed|canceled/i.test(answer.body?.status || "")) return { problem: reason(target, { status: 500, body: answer.body }) };
      const at = answer.progress ? new URL(answer.progress) : from;
      if (!at || at.origin !== "https://management.azure.com") return { problem: "not_readable" };
      from = at;
      await pause();
      answer = await azure("GET", at.pathname, null, at.search.slice(1));
      if (!answer.progress) answer.progress = at.href;
    }
    return { problem: answer.status < 300 ? "timeout" : reason(target, answer) };
  }

  async function readMachine(target, [first, next] = plan().bodies.vm[target.os]) {
    let packed = "";
    for (let page = 1, size = 1; (page - 1) * PART < size && page <= 400; page += 1) {
      const number = target.os === "windows" ? `$page = ${page}` : `PAGE=${page}`;
      const got = await part(target, page === 1 ? first : { ...next, script: [number, ...next.script.slice(1)] });
      if (got.problem) return got;
      if (/FDAI locked IADF/.test(got.text)) return { problem: "disk_locked" };
      const found = got.text.replace(/[\r\n]/g, "").match(/FDAI (\d+) (\d+) ([A-Za-z0-9+/=]*) IADF/);
      if (!found || Number(found[1]) !== page || !Number(found[2])) return { problem: "not_readable" };
      size = Number(found[2]);
      packed += found[3];
    }
    return { packed };
  }

  // ---- a copy of the disks, opened in a machine that exists only for this ----
  const undoing = asked.undoing;
  const ours = group => group.body?.tags?.["fdai:purpose"] === plan().bodies.copy.tags["fdai:purpose"];
  const steady = event => event.preventDefault();

  /** Deletes the group and waits until Azure no longer knows it. */
  async function clear(target) {
    const now = await azure("GET", target.copy, null, withGroup());
    if (now.status === 404) return "";
    if (now.status !== 200 || !ours(now)) return now.status === 200 ? "copy_not_ours" : refused(now);
    let gone = { status: 409 };
    for (let i = 0; i < 300; i += 1) {
      if (gone.status >= 300 && gone.status !== 404 && i % 10 === 0) gone = await azure("DELETE", target.copy, null, withGroup()).catch(() => gone);
      if (gone.status === 401 || gone.status === 403) return refused(gone);
      await pause();
      const left = await azure("GET", target.copy, null, withGroup()).catch(() => null);
      if (left?.status === 404) return "";
    }
    return "copy_left";
  }

  /** Makes the copy and the closed machine. Another size is tried when the region has none of the first. */
  async function make(target, disks) {
    const all = plan().bodies.copy, at = target.copy + all.deployment_path;
    const group = await azure("PUT", target.copy, { location: target.region, tags: all.tags }, withGroup());
    if (group.status >= 300) return { problem: refused(group) };
    let data = Math.min(disks, all.most), why = "";
    for (let n = 0; n < all.sizes.length;) {
      const parameters = { vm: { value: target.path }, windows: { value: target.os === "windows" }, data: { value: data }, size: { value: all.sizes[n] } };
      let now = await azure("PUT", at, { properties: { ...all.deployment.properties, parameters } }, withGroup());
      for (let i = 0; i < 300 && now.status < 300 && !/^(succeeded|failed|canceled)$/i.test(now.body?.properties?.provisioningState || ""); i += 1) {
        await pause();
        now = await azure("GET", at, null, withGroup());
      }
      if (now.status < 300 && /^succeeded$/i.test(now.body?.properties?.provisioningState || "")) return { left: disks - data };
      why = JSON.stringify(now.body?.properties?.error || now.body?.error || "");
      if (now.status === 401 || now.status === 403 || /AuthorizationFailed/.test(why)) return { problem: "no_role" };
      if (/DisallowedByPolicy/.test(why)) return { problem: "copy_policy" };
      if (/SkuNotAvailable|Quota|AllocationFailed|not available|InvalidParameter.*vmSize/i.test(why)) n += 1;
      // A data disk of a kind that cannot be copied does not keep the system from being read.
      else if (data) data = 0;
      else break;
    }
    return { problem: "copy_failed" };
  }

  async function readCopy(state) {
    const target = state.target, details = kit.details([state]);
    const now = await azure("GET", target.path, null, withState());
    if (now.status !== 200) return refused(now);
    window.addEventListener("beforeunload", steady);
    let got, kept = "";
    try {
      step(T("지난번에 남은 임시 리소스가 있는지 확인하고 있습니다.", "Checking for temporary resources of an earlier run."));
      const before = await clear(target);
      if (before) return before;
      step(T("디스크를 복사하고 임시 환경을 만들고 있습니다. 보통 2분 걸립니다.", "Copying the disks and making the temporary environment. This usually takes two minutes."));
      got = await make(target, (now.body?.properties?.storageProfile?.dataDisks || []).length).catch(e => ({ problem: e.code || "azure_not_reached" }));
      if (!got.problem) {
        step(T("복사한 디스크에서 소프트웨어 목록을 읽고 있습니다. 보통 2~5분 걸립니다.", "Reading the software list from the copied disks. This usually takes two to five minutes."));
        const [first, next] = plan().bodies.copy[target.os], left = target.os === "windows" ? `$left = ${got.left}` : `LEFT=${got.left}`;
        got = await readMachine({ ...target, path: target.copy + plan().bodies.copy.reader_path }, [{ ...first, script: [first.script[0], left, ...first.script.slice(2)] }, next])
          .catch(e => ({ problem: e.code || "azure_not_reached" }));
      }
      const sent = got.problem ? { failure: plain(got.problem === "copy_policy" ? "copy_failed" : got.problem) } : { listing: got.packed };
      kept = await own("/result", { key: target.key, copied: true, ...sent }).then(found => { state.found = found; return ""; }, e => e.code || "failed");
    } finally {
      // Whatever happened, the copy goes away, and only an answer that it is gone counts.
      step(T("임시 리소스를 지우고 있습니다. 창을 닫지 마세요.", "Deleting the temporary resources. Keep this window open."));
      state.stays = await clear(target).catch(e => e.code || "copy_left");
      if (!state.stays) await record("undone", 1, 0, details).catch(() => null);
      window.removeEventListener("beforeunload", steady);
    }
    return state.stays && got && !got.problem ? "copy_left" : got?.problem || kept;
  }

  const pack = async text => {
    const packed = new Uint8Array(await new Response(new Blob([text]).stream().pipeThrough(new CompressionStream("gzip"))).arrayBuffer());
    let out = "";
    for (let at = 0; at < packed.length; at += 32768) out += String.fromCharCode(...packed.subarray(at, at + 32768));
    return btoa(out);
  };

  // The package lists of a function app, from the names of its files and from the lists that npm and .NET write.
  // Nothing runs in the app for it. What names no package stays open, with its reason.
  async function readHost(target) {
    const lines = [["v", "1"], ["os", "", "", target.os === "windows" ? "windows/x64" : "linux/x86_64", ""]];
    const say = (...values) => lines.push(values.map(v => String(v ?? "").replace(/[\x00-\x1f]/g, "")));
    let asked = 0;
    const get = async file => {
      asked += 1;
      for (let i = 0; ; i += 1) {
        const answer = await azure("GET", `${target.path}/hostruntime/admin/vfs/${file.split("/").map(encodeURIComponent).join("/")}`, null, ofWeb("relativePath=1"));
        if (answer.status === 200) return answer.body;
        if (answer.status === 404 && file) return null;
        // An app that slept needs a moment to start.
        if (i > 5 || ![404, 408, 429, 500, 502, 503, 504].includes(answer.status)) throw Object.assign(new Error("host"), { code: reason(target, answer) });
        await pause();
      }
    };
    const list = async folder => { const found = await get(folder ? `${folder}/` : ""); return Array.isArray(found) ? found : []; };
    const isFolder = f => f.mime === "inode/directory";
    const root = await list("");
    const folder = name => root.some(f => f.name === name && isFolder(f));
    const runtime = target.runtime || "";
    if (runtime) say("image", runtime);

    // .NET: the program names its libraries and the runtime that it asks for.
    for (const at of ["", ...(folder("bin") ? ["bin"] : [])]) {
      for (const f of at ? await list(at) : root) {
        const file = at ? `${at}/${f.name}` : f.name;
        if (/\.deps\.json$/.test(f.name)) {
          for (const [id, of] of Object.entries((await get(file))?.libraries || {})) if (["package", "runtimepack"].includes(of?.type)) say("net", file, of.type, id);
        } else if (/\.runtimeconfig\.json$/.test(f.name)) {
          const options = (await get(file))?.runtimeOptions || {};
          for (const one of options.frameworks || [options.framework]) if (one?.name) say("fw", file, one.name, one.version);
        } else if (!isFolder(f) && (f.size > 900000 && /^[^.]+$|\.exe$/i.test(f.name))) say("cut", "program_unread", file);
      }
    }

    // Python: the folder of each package has its name and version.
    const python = [];
    if (folder(".python_packages")) {
      const under = await list(".python_packages/lib");
      python.push(...under.filter(isFolder).map(f => (f.name === "site-packages" ? ".python_packages/lib/site-packages" : `.python_packages/lib/${f.name}/site-packages`)));
    }
    let named = 0;
    for (const at of python) {
      for (const f of await list(at)) {
        const found = isFolder(f) && f.name.match(/^(.+?)-([0-9][^-]*)(?:-py[\d.]+)?\.(?:dist|egg)-info$/);
        if (found) { say("py", `${at}/${f.name}`, found[1], found[2]); named += 1; }
      }
    }
    if (!named && root.some(f => f.name === "requirements.txt" && f.size > 1)) say("cut", "packages_unread");

    // Node.js: npm writes down everything that it installed.
    if (folder("node_modules")) {
      const lock = (await get("node_modules/.package-lock.json"))?.packages;
      if (lock) {
        for (const [at, of] of Object.entries(lock)) if (at.includes("node_modules/") && !of.link) say("npm", at, of.name || at.split("node_modules/").pop(), of.version);
      } else {
        const top = (await list("node_modules")).filter(f => isFolder(f) && !f.name.startsWith("."));
        const names = [];
        for (const f of top) names.push(...(f.name.startsWith("@") ? (await list(`node_modules/${f.name}`)).filter(isFolder).map(g => `${f.name}/${g.name}`) : [f.name]));
        const left = names.slice(0, 1500);
        await Promise.all(Array.from({ length: 8 }, async () => {
          for (let n = left.shift(); n; n = left.shift()) {
            const own_ = await get(`node_modules/${n}/package.json`);
            if (own_?.name && own_.version) say("npm", `node_modules/${n}`, own_.name, own_.version);
          }
        }));
        // Packages inside of packages have no list here.
        say("cut", "packages_inside_unread");
      }
    } else if (root.some(f => f.name === "package.json")) {
      const wants = Object.keys((await get("package.json"))?.dependencies || {});
      if (wants.length) say("cut", "program_unread", "package.json");
    }

    // Java: a library is named by its file.
    let jars = 0;
    for (const at of ["", ...(folder("lib") ? ["lib"] : [])]) for (const f of at ? await list(at) : root) if (/\.jar$/i.test(f.name)) { say("jar", at ? `${at}/${f.name}` : f.name, "", f.name, ""); jars += 1; }
    if (jars) say("cut", "jars_by_name");
    if (folder("Modules")) say("cut", "powershell_modules_unread");
    lines.push(["end"]);
    return { packed: await pack(lines.map(l => l.join("\t")).join("\n") + "\n"), asked };
  }

  async function readApp(target) {
    if (target.no_command) return readHost(target);
    const answer = await azure("POST", `${target.path}/extensions/api/command`, plan().bodies.app[target.os], ofWeb());
    // Some plans of Functions run no command, but the host of the functions names its files.
    if (target.functions && answer.status >= 400 && reason(target, answer) === "not_supported") return readHost(target);
    if (answer.status >= 300) return { problem: reason(target, answer) };
    const result = answer.body?.properties || answer.body || {};
    const packed = String(result.Output || "").trim();
    return /^[A-Za-z0-9+/=]+$/.test(packed) ? { packed } : { problem: "not_readable" };
  }

  // Each instance on its own, some at a time. One that fails does not stop the others.
  async function readSet(state) {
    const target = state.target;
    if (!state.instances) Object.assign(state, await ofSet(target));
    if (!state.instances) return state.problem;
    const left = [...state.instances], problems = [];
    const work = async () => {
      for (let n = left.shift(); n !== undefined; n = left.shift()) {
        const instance = { ...target, path: `${target.path}/virtualMachines/${n}` };
        const got = await readMachine(instance).catch(e => ({ problem: e.code || "azure_not_reached" }));
        const sent = got.problem ? { failure: plain(got.problem) } : { listing: got.packed };
        const kept = await own("/result", { key: target.key, instance: n, ...sent }).catch(e => ({ refused: e.code || "failed" }));
        if (got.problem || kept.refused) problems.push(got.problem || kept.refused);
      }
    };
    await Promise.all(Array.from({ length: 8 }, work));
    if (problems.length === state.instances.length) return problems[0];
    state.found = { ...await own("/result", { key: target.key, finished: true }), instances: state.instances.length - problems.length, of: state.instances.length + state.rest };
    return "";
  }

  const plain = problem => (problem === "no_role" ? "no_permission" : KNOWN.includes(problem) ? problem : "not_readable");
  async function turnOn(state) {
    const target = state.target;
    if (state.copy) return readCopy(state);
    if (isSet(target)) return readSet(state);
    const got = await (isVm(target) ? readMachine(target) : readApp(target)).catch(e => ({ problem: e.code || "azure_not_reached" }));
    if (got.problem) {
      await own("/result", { key: target.key, failure: plain(got.problem) }).catch(() => null);
      return got.problem;
    }
    state.found = await own("/result", { key: target.key, listing: got.packed });
    return "";
  }

  const line = (label, value) => `<dt>${label}</dt><dd>${value}</dd>`;
  const kindOf = t => [isSet(t) ? T("VM 확장 집합", "VM scale set") : isVm(t) ? T("가상 머신", "Virtual machine") : t.functions ? "Functions" : "App Service", t.os === "windows" ? "Windows" : "Linux"].join(" · ");
  const where = t => [t.subscription, t.group].filter(Boolean).join(" · ");
  const lastRead = t => (t.read_at ? T(`마지막으로 읽은 날: ${String(t.read_at).slice(0, 10)}`, `Last read: ${String(t.read_at).slice(0, 10)}`) : T("아직 읽지 않음", "Never read"));
  const PROBLEM = { vm_stopped: T("꺼져 있음", "Not running"), vm_agent: T("에이전트 없음", "No agent"), no_role: T("역할 없음", "No role") };
  const COPY = { vm_stopped: T("꺼져 있어 디스크 사본으로 읽음", "Off, read from a copy of its disks"), vm_agent: T("에이전트가 없어 디스크 사본으로 읽음", "No agent, read from a copy of its disks") };
  const form = (states, picked) => `<h2>${T("읽을 대상", "What to read")}</h2><div class="ls-card">${states.map(({ target: t, problem, instances, copy }) => {
    const text = `<span>${esc(t.name)}<small>${esc(kindOf(t))} · ${esc(where(t))}</small><small>${instances ? T(`실행 중인 인스턴스 ${instances.length}대`, `${instances.length} running instance(s)`) + " · " : copy ? `${COPY[copy]} · ` : ""}${esc(lastRead(t))}</small></span>`;
    return problem ? `<div class="ls-line">${text}<em class="bad">${esc(PROBLEM[problem] || T("확인하지 못함", "Not readable"))}</em></div>`
      : `<label class="ls-line"><input type="checkbox" data-pick="${esc(t.path)}"${picked.has(t.path) ? " checked" : ""}>${text}</label>`;
  }).join("")}</div>`;
  const scripts = chosen => [...new Set(chosen.map(({ target: t, copy }) => (t.no_command ? `GET ${t.path}/hostruntime/admin/vfs/`
    : copy ? `${plan().bodies.copy[t.os][0].script.join("\n")}\n\n${JSON.stringify(plan().bodies.copy.deployment.properties.template, null, 1)}`
      : isVm(t) ? plan().bodies.vm[t.os][0].script.join("\n") : plan().bodies.app[t.os].command)))].join("\n\n");
  const review = chosen => {
    const copy = chosen.find(s => s.copy);
    return `<div class="ls-card">${chosen.map(({ target: t, instances }) => `<div class="ls-line"><span>${esc(t.name)}<small>${esc(kindOf(t))} · ${esc(where(t))}</small></span><em>${instances ? T(`인스턴스 ${instances.length}대에서 목록 읽기`, `Read the list in ${instances.length} instance(s)`) : copy ? T("디스크 사본에서 목록 읽기", "Read the list from a copy of the disks") : T("소프트웨어 목록 읽기", "Read the software list")}</em></div>`).join("")}</div>
    <dl class="ls-facts" style="margin-top:16px">
    ${copy ? line(T("읽는 방법", "How"), T(`${copy.copy === "vm_agent" ? "에이전트가 응답하지 않아" : "꺼져 있어"} 디스크를 복사해서 읽습니다. 가상 머신은 켜지 않고, 원래 디스크도 바꾸지 않습니다.`, `${copy.copy === "vm_agent" ? "Its agent does not answer" : "It is off"}, so its disks are copied and read. The virtual machine is not started and its own disks are not changed.`)) : ""}
    ${copy ? line(T("잠시 만드는 것", "Made for a moment"), T(`리소스 그룹 ${esc(copy.target.copy.split("/").pop())} 안에 디스크 사본과 작은 가상 머신 1대. 인터넷과 다른 네트워크로 나가는 길과 들어오는 길을 모두 막고, 권한도 주지 않습니다.`, `A copy of the disks and one small virtual machine in the resource group ${esc(copy.target.copy.split("/").pop())}. Every way in and out is closed, and it has no permissions.`)) : ""}
    ${line(T("읽는 것", "What is read"), T("설치된 패키지와 라이브러리의 이름과 버전, 실행 중인 서비스와 IIS 사이트의 이름과 실행 파일 위치.", "Names and versions of installed packages and libraries, and the names and program paths of running services and IIS sites."))}
    ${line(T("읽지 않는 것", "What is not read"), T("파일의 내용, 설정값, 암호, 업무 데이터.", "The content of files, settings, passwords and business data."))}
    ${copy ? line(T("끝난 뒤", "Afterwards"), T("리소스 그룹을 바로 지우고, Azure에서 사라졌는지 확인합니다. 디스크 사본은 남지 않습니다.", "The resource group is deleted at once, and Azure is asked whether it is gone. No copy of a disk stays."))
      + line(T("시간과 요금", "Time and cost"), T("보통 10분 안팎이 걸립니다. 그동안의 가상 머신과 디스크 요금이 구독에 나옵니다. 보통 몇백 원입니다.", "Usually about ten minutes. The subscription pays for the machine and the disks during that time, usually well below one dollar."))
      : line(T("바뀌는 것", "What changes"), chosen.some(s => isVm(s.target)) ? T("없습니다. 목록은 임시 파일 하나에 잠시 두었다가 바로 지웁니다.", "Nothing. The list stays in one temporary file for a moment and is then deleted.") : T("없습니다.", "Nothing."))}</dl>
    ${plan().bodies ? `<details><summary>${T("실행할 스크립트 보기", "Show the script")}</summary><pre>${esc(scripts(chosen))}</pre></details>` : ""}`;
  };

  const kit = {
    title: T("설치된 소프트웨어 읽기", "Read installed software"),
    role: T("가상 머신은 가상 머신 기여자, App Service는 웹 사이트 기여자, 꺼진 가상 머신은 구독의 기여자", "Virtual Machine Contributor for a virtual machine, Website Contributor for App Service, Contributor on the subscription for a virtual machine that is off"),
    none: T("읽을 가상 머신이나 App Service가 없습니다.", "There is no virtual machine and no App Service to read."),
    ownerOnly: T("콘솔 소유자만 가상 머신이나 App Service 안을 읽도록 승인할 수 있습니다.", "Only a Console Owner can approve a look into a virtual machine or an App Service."),
    noApp: T("이 콘솔에는 Microsoft 로그인 앱이 없어 이 기능을 쓸 수 없습니다.", "This Console has no Microsoft sign-in app, so this cannot be used."),
    undoTitle: T("임시 리소스 지우기", "Delete temporary resources"),
    undoLead: T("디스크 사본을 읽으려고 만든 리소스 그룹이 남아 있습니다. 지우면 그 안의 디스크 사본과 임시 가상 머신이 함께 지워집니다. 원래 가상 머신은 그대로입니다.", "The resource group for reading a disk copy still exists. Deleting it removes the disk copies and the temporary machine in it. The original machine stays as it is."),
    undoNothing: T("남은 임시 리소스가 없습니다.", "No temporary resources are left."),
    undoState: T("지울 리소스 그룹", "Will be deleted"),
    undoLine: s => s.target.copy.split("/").pop(),
    undoButton: T("지우기", "Delete"),
    undone: () => T("임시 리소스를 지웠고, Azure에서 사라진 것을 확인했습니다.", "The temporary resources are deleted, and Azure no longer lists them."),
    turnOff: s => clear(s.target),
    first: un => un ? T("디스크 사본을 읽으려고 만든 임시 리소스가 남아 있는지 확인하고 지웁니다.", "This looks for temporary resources of a disk copy and deletes them.") : T("알려진 취약점이 있는 소프트웨어를 찾기 위해, 고른 대상 안에서 설치된 소프트웨어의 이름과 버전을 한 번 읽습니다. FDAI에는 그럴 권한이 없으므로 지금 로그인하는 본인의 Azure 권한으로 처리합니다.", "To find software with known vulnerabilities, this reads the names and versions of the installed software once, inside the targets you pick. FDAI has no right to do that, so your own Azure permission is used."),
    facts: role => `<h2>${T("알아 둘 것", "Good to know")}</h2><dl class="ls-facts">
      ${line(T("필요한 역할", "Needed role"), esc(role))}
      ${line(T("승인 범위", "What you approve"), T("고른 대상을 이번에 한 번 읽는 것만 승인합니다. 다음에 다시 읽으려면 다시 승인해야 합니다. 새 취약점은 이미 읽은 목록과 매일 비교합니다.", "One reading of the targets you pick. Another reading needs another approval. New vulnerabilities are compared every day with the list that was read."))}
      ${line(T("걸리는 시간", "How long it takes"), T("가상 머신은 한 대에 보통 1~5분, App Service는 몇 초 걸립니다. 확장 집합은 실행 중인 인스턴스를 8대씩 읽습니다. 꺼진 가상 머신은 디스크 사본을 만들어 읽으므로 10분 안팎 걸립니다. 우선순위를 가장 낮게 두어 업무에 영향을 줄입니다.", "Usually one to five minutes for a virtual machine and some seconds for an App Service. The running instances of a scale set are read eight at a time. A machine that is off takes about ten minutes, because its disks are copied. It runs with the lowest priority."))}
      ${line(T("격리", "Isolation"), T("받은 목록은 권한과 네트워크가 없는 별도 프로세스에서만 풀고, 확인된 이름과 버전만 저장합니다.", "The list is unpacked only in a separate process without permissions and network. Only checked names and versions are stored."))}
      ${line(T("기록", "Record"), T("누가 언제 어떤 대상을 읽게 했는지 감사 기록에 남습니다.", "The audit log keeps who let which target be read and when."))}</dl>`,
    targets, inspect, turnOn, review,
    form: one ? null : form,
    changes: () => true,
    pick: () => !!one,
    wrong: chosen => (!chosen.length ? T("읽을 대상을 고르세요.", "Pick a target.")
      : chosen.length > 1 && chosen.some(s => s.copy) ? T("디스크 사본으로 읽는 가상 머신은 한 번에 한 대씩만 승인할 수 있습니다.", "A virtual machine that is read from a copy of its disks is approved on its own, one at a time.") : ""),
    lineName: s => s.target.name,
    details: list => list.map(s => ({ name: s.target.name.slice(0, 200), access: keyOf(s) })),
    done: n => T(`${n}개의 소프트웨어 목록을 읽었습니다.`, `The software list of ${n} target(s) was read.`),
    after: (un, fine) => un ? "" : `${T("찾은 결과는 취약점 화면에 나옵니다.", "The findings are on the vulnerability screen.")}</p><div class="ls-card">${fine.map(s => `<div class="ls-line"><span>${esc(s.target.name)}<small>${s.found?.of ? T(`인스턴스 ${s.found.of}대 중 ${s.found.instances}대 읽음 · `, `${s.found.instances} of ${s.found.of} instances read · `) : ""}${T(`소프트웨어 ${s.found?.packages ?? 0}개`, `${s.found?.packages ?? 0} software items`)}</small></span><em>${s.found?.compared ? T(`취약점 ${s.found.issues ?? 0}건`, `${s.found.issues ?? 0} vulnerabilities`) : T("비교 대기", "Not compared yet")}</em></div>`).join("")}</div><p>${fine.some(s => s.copy) ? T("디스크 사본과 임시 가상 머신은 지웠고, Azure에서 사라진 것을 확인했습니다.", "The disk copies and the temporary machine are deleted, and Azure no longer lists them.") : ""}`,
  };
  return kit;
};
