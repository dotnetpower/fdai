// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// System diagnostics: the health check of FDAI itself, its status code, and the diagnostic file.
(() => {
  const byId = (id) => document.getElementById(id);
  const API = "/api/v1/settings/health";
  const FILE = "/api/v1/settings/diagnostic-file";
  const parts = () => window.FdaiParts;
  const t = (ko, en) => parts().tx(ko, en);
  const words = (v) => (v && typeof v === "object" ? (v.day !== undefined ? dayOf(v.day) : v.at !== undefined ? when(v.at) : t(v.ko, v.en)) : v ?? "");
  const when = (secs) => window.fdaiOutboundPaths?.when(secs, true) || "";
  // People record a day, so no time of the day is shown.
  const dayOf = (secs) => new Intl.DateTimeFormat(t("ko-KR", "en-US"), { dateStyle: "medium" }).format(new Date(secs * 1000));
  const seen = (times) => {
    if (!times) return "";
    const [first, last] = times.map(when);
    return first === last ? ` · ${first}` : ` · ${first} ~ ${last}`;
  };
  const src = { status: "idle", data: null, error: null, run: 0 };
  const file = { hours: 24, run: 0 };

  const STATES = {
    problem: ["문제", "Problem", "sec"],
    attention: ["주의", "Attention", "sre"],
    unknown: ["확인 불가", "Not checked", "neutral"],
    ok: ["정상", "OK", "live"],
  };
  const ORDER = Object.keys(STATES);
  const mark = (state) => ({ text: t(STATES[state][0], STATES[state][1]), tone: STATES[state][2] });
  const stateBadge = (state) => parts().badge(mark(state).text, mark(state).tone);

  /* ---------- Health ---------- */

  async function load({ again = false } = {}) {
    const run = ++src.run;
    if (!src.data) {
      src.status = "loading";
      draw();
    }
    try {
      const data = await parts().fetchJson(`${API}${again ? "?fresh=true" : ""}`, { signal: new AbortController().signal });
      if (run !== src.run) return;
      Object.assign(src, { status: "ready", data, error: null });
    } catch (error) {
      if (run !== src.run) return;
      if (src.data && again) throw error;
      Object.assign(src, { status: "failed", error });
    }
    draw();
  }

  function drawVerdict(data) {
    const box = byId("slHealthVerdict");
    const count = (state) => data.checks.filter((c) => c.state === state).length;
    const line = document.createElement("div");
    line.className = "sl-health-verdict";
    line.append(stateBadge(data.state));
    ORDER.forEach((state) => {
      const n = count(state);
      if (!n && state !== "ok") return;
      const item = document.createElement("span");
      item.textContent = `${mark(state).text} ${n.toLocaleString()}`;
      line.append(item);
    });
    const code = document.createElement("div");
    code.className = "sl-health-code";
    const label = document.createElement("span");
    label.textContent = t("상태 코드", "Status code");
    const text = document.createElement("code");
    text.className = "cell-mono";
    text.id = "slHealthCode";
    text.textContent = data.code.text;
    code.append(
      label,
      text,
      parts().button({ label: t("복사", "Copy"), kind: "quiet", onClick: () => copy(data.code.text) }),
      parts().button({ label: t("풀이", "Meaning"), kind: "quiet", onClick: (ev) => openCode(ev.currentTarget) }),
    );
    box.replaceChildren(line, code);
  }

  async function copy(text) {
    await navigator.clipboard.writeText(text);
    window.fdaiShowToast?.(t("복사했습니다", "Copied"));
  }

  function draw() {
    const list = byId("slHealthList");
    if (!list || !parts()) return;
    const verdict = byId("slHealthVerdict");
    byId("slHealthFile").disabled = src.error?.status === 403;
    if (src.status === "failed") {
      verdict.replaceChildren();
      byId("slHealthAt").textContent = "";
      list.replaceChildren(src.error?.status === 403
        ? parts().state("error", { title: t("소유자만 볼 수 있습니다", "Only an owner can see this"), text: t("상태 점검에는 설치 전체의 구독 이름과 오류가 들어 있습니다.", "The health check names subscriptions and errors of the whole installation.") })
        : parts().failure(src.error, () => load()));
      return;
    }
    if (src.status !== "ready") {
      verdict.replaceChildren(parts().loading(1));
      list.replaceChildren(parts().loading(8));
      return;
    }
    const data = src.data;
    drawVerdict(data);
    byId("slHealthAt").textContent = when(data.checked_at);
    const focused = list.querySelector(":focus")?.dataset.checkId;
    const ul = document.createElement("ul");
    ul.className = "fp-list";
    data.checks.slice().sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state)).forEach((c) => {
      const row = parts().row({ badge: stateBadge(c.state), title: words(c.name), sub: words(c.reason), end: c.code || "", onOpen: (trigger) => openCheck(c, trigger) });
      row.dataset.checkId = c.id;
      const li = document.createElement("li");
      li.append(row);
      ul.append(li);
    });
    list.replaceChildren(ul);
    if (focused) list.querySelector(`[data-check-id="${CSS.escape(focused)}"]`)?.focus({ preventScroll: true });
    parts().drawer.syncLink();
  }

  function openCheck(c, trigger) {
    const calm = c.state === "ok";
    return parts().drawer.open({
      id: `check:${c.id}`,
      title: words(c.name),
      badge: mark(c.state),
      summary: words(c.reason),
      facts: (c.facts || []).map(([label, value]) => [words(label), words(value)]).concat(c.code ? [[t("상태 코드", "Status code"), c.code]] : []),
      sections: [c.items?.length ? {
        title: words(c.items_title),
        count: String(c.items.length),
        list: c.items.map((i) => ({ name: words(i.name), sub: [i.day ? dayOf(i.day) : "", words(i.sub)].filter(Boolean).join(" · ") + seen(i.seen), badge: i.badge ? { text: words(i.badge.text), tone: i.badge.tone } : null })),
      } : null, c.id === "backup" ? { title: t("기록 추가", "Add a record"), node: backupForm() } : null].filter(Boolean),
      next: {
        text: calm ? t("할 일은 없습니다.", "Nothing needs to be done.") : "",
        steps: calm ? [] : (c.steps || []).map(words),
        links: (c.links || []).map((l) => ({ label: words(l.label), href: l.href }))
          .concat(calm ? [] : [{ label: t("진단 파일 받기", "Get the diagnostic file"), onClick: () => openFile(byId("slHealthFile")) }]),
      },
      where: null,
      context: { entity_kind: "self_health", raw_reason: `${mark(c.state).text} · ${words(c.reason)}` },
    }, trigger);
  }

  /* ---------- Record of a backup or a restore drill ---------- */

  const KINDS = [["copy", "백업 보관", "Backup stored"], ["drill", "복원 훈련", "Restore drill"]];
  const RESULTS = [["ok", "성공", "Succeeded"], ["failed", "실패", "Failed"]];
  const REFUSED = {
    invalid_time: ["날짜를 확인하세요.", "Check the date."],
    invalid_duration: ["걸린 시간은 1분부터 20,160분까지 넣을 수 있습니다.", "The duration must be between 1 and 20,160 minutes."],
    changed_meanwhile: ["다른 사람이 방금 기록했습니다. 다시 저장하세요.", "Somebody added a record just now. Save again."],
  };

  function backupForm() {
    const made = { what: "copy", result: "ok" };
    const box = document.createElement("form");
    box.className = "sl-health-record";
    const field = (label, control) => {
      const wrap = document.createElement("label");
      const name = document.createElement("span");
      name.textContent = label;
      wrap.append(name, control);
      return wrap;
    };
    const input = (type, more) => Object.assign(document.createElement("input"), { className: "cs-input", type, ...more });
    const today = new Date();
    const day = input("date", { required: true });
    day.value = day.max = [today.getFullYear(), String(today.getMonth() + 1).padStart(2, "0"), String(today.getDate()).padStart(2, "0")].join("-");
    const minutes = input("number", { min: "1", max: "20160", step: "1", inputMode: "numeric" });
    const took = field(t("데이터를 다시 쓸 수 있을 때까지 걸린 시간 (분, 선택)", "Minutes until the data was usable (optional)"), minutes);
    took.hidden = true;
    const chips = (label, items, key, after) => parts().chips({
      label,
      items: items.map(([id, ko, en]) => ({ key: id, label: t(ko, en) })),
      active: made[key],
      onChange: (id) => { made[key] = id; after?.(); },
    });
    const out = document.createElement("p");
    out.setAttribute("role", "alert");
    const save = async () => {
      if (!box.reportValidity()) return;
      const [y, m, d] = day.value.split("-").map(Number);
      const at = Math.floor((day.value === day.max ? Date.now() : new Date(y, m - 1, d, 12).getTime()) / 1000);
      const body = { what: made.what, at, ok: made.result === "ok" };
      if (made.what === "drill" && minutes.value) body.minutes = Number(minutes.value);
      const res = await fetch("/api/v1/settings/restore-records", { method: "POST", headers: { "content-type": "application/json", accept: "application/json" }, body: JSON.stringify(body) }).catch(() => null);
      if (!res?.ok) {
        const known = REFUSED[(await res?.json().catch(() => null))?.error];
        out.textContent = known ? t(...known) : t("저장하지 못했습니다. 잠시 뒤 다시 시도하세요.", "Not saved. Try again in a moment.");
        return;
      }
      window.fdaiShowToast?.(t("기록했습니다", "Recorded"));
      await load({ again: true }).catch(() => {});
      openById("check:backup");
    };
    const go = parts().button({ label: t("기록 저장", "Save the record"), onClick: save });
    box.append(
      chips(t("한 일", "What was done"), KINDS, "what", () => { took.hidden = made.what !== "drill"; }),
      chips(t("결과", "Result"), RESULTS, "result"),
      field(t("날짜", "Date"), day), took, go, out,
    );
    box.addEventListener("submit", (ev) => { ev.preventDefault(); go.click(); });
    return box;
  }

  /* ---------- Status code ---------- */

  function openCode(trigger) {
    const { code } = src.data;
    return parts().drawer.open({
      id: "check:code",
      title: t("상태 코드", "Status code"),
      badge: mark(src.data.state),
      meta: code.text,
      facts: code.parts.map((p) => [p.code, words(p.meaning)]),
      sections: [{ title: t("코드에 없는 내용", "What the code leaves out"), text: t("고객 이름, 구독, 계정, IP, 자원 이름은 들어 있지 않습니다.", "It holds no customer name, subscription, account, IP address or resource name.") },
        { title: t("밖으로 나가는 때", "When it leaves"), text: t(
          "업데이트를 미리 보거나 실행하면 릴리스 목록을 요청할 때 이 코드와 설치를 구분하는 해시가 함께 전달됩니다. Console이 스스로 보내지는 않습니다. 보내지 않으려면 업데이트할 때 --installation-report off를 선택하세요. 이 선택은 다음 업데이트에도 유지됩니다.",
          "A preview or an update sends this code, and a hash that tells installations apart, with its request for the release list. The Console itself sends nothing. To send neither, choose --installation-report off for the update; later updates remember it.") }],
      where: null,
    }, trigger);
  }

  /* ---------- Diagnostic file ---------- */

  const PERIODS = [[1, "최근 1시간", "Last hour"], [24, "최근 24시간", "Last 24 hours"], [168, "최근 7일", "Last 7 days"]];
  const size = (bytes) => (bytes < 1024 ? `${bytes} B` : `${(bytes / 1024).toFixed(bytes < 10_240 ? 1 : 0)} KB`);

  function openFile(trigger) {
    const run = ++file.run;
    const foot = document.createElement("div");
    foot.className = "sl-health-foot";
    let ready = null;
    const save = parts().button({ label: t("파일 내려받기", "Download the file"), kind: "main", onClick: () => download(ready) });
    save.id = "slHealthDownload";
    save.disabled = true;
    foot.append(save);
    const period = parts().chips({
      label: t("기간", "Period"),
      items: PERIODS.map(([key, ko, en]) => ({ key, label: t(ko, en) })),
      active: file.hours,
      onChange: (key) => { file.hours = key; openFile(); },
    });
    return parts().drawer.open({
      id: "check:file",
      part: String(file.hours),
      title: t("진단 파일", "Diagnostic file"),
      summary: t("원인을 찾는 데 필요한 상태와 오류만 담습니다. 이 화면에서 직접 내려받을 때만 만들어지고 밖으로 보내지 않습니다.", "It holds only the state and the errors that help to find a cause. It is made when you download it here and is not sent anywhere."),
      sections: [{ title: t("기간", "Period"), node: period }],
      pending: [t("파일 내용", "Contents of the file")],
      foot,
      where: null,
      load: async (signal) => {
        const made = await parts().fetchJson(`${FILE}?hours=${file.hours}`, { signal });
        if (run === file.run) {
          ready = made;
          save.disabled = false;
        }
        const text = document.createElement("pre");
        text.className = "fp-copy-text sl-health-preview";
        text.tabIndex = 0;
        text.textContent = made.text;
        return {
          facts: [[t("크기", "Size"), size(made.bytes)], ...made.contents.map((c) => [words(c.name), words(c.value)])],
          sections: [
            { title: t("가린 정보", "Hidden information"), list: made.masked.map((m) => ({ name: words(m.name), sub: words(m.how), badge: { text: t(`${m.count}개`, String(m.count)), tone: "neutral" } })), empty: t("가릴 정보가 없었습니다.", "There was nothing to hide.") },
            { title: t("내려받을 내용 그대로", "Exactly what is downloaded"), node: text },
            { title: t("가명의 실제 이름", "Real name of an alias"), node: aliasSearch() },
          ],
        };
      },
    }, trigger);
  }

  // Only here, inside the installation, an alias of the file leads back to its name.
  function aliasSearch() {
    const box = document.createElement("form");
    box.className = "sl-health-alias";
    const input = document.createElement("input");
    input.className = "cs-input";
    input.type = "search";
    input.maxLength = 40;
    input.autocomplete = "off";
    input.placeholder = "sub#1a2b3c4d";
    input.setAttribute("aria-label", t("가명", "Alias"));
    const out = document.createElement("p");
    out.setAttribute("role", "status");
    out.setAttribute("data-i18n-skip", "");
    const find = async () => {
      const q = input.value.trim();
      if (!q) return;
      const found = await parts().fetchJson(`${FILE}/name?alias=${encodeURIComponent(q)}`);
      out.textContent = found.name || t("이 설치에서 찾지 못했습니다", "Not found in this installation");
    };
    const go = parts().button({ label: t("찾기", "Find"), onClick: find });
    box.append(input, go, out);
    box.addEventListener("submit", (ev) => { ev.preventDefault(); go.click(); });
    return box;
  }

  async function download(made) {
    if (!made) return;
    const res = await fetch(`${FILE}/downloads`, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify({ hours: made.hours, sha256: made.sha256 }),
    });
    if (!res.ok) throw Object.assign(new Error(`HTTP ${res.status}`), { status: res.status });
    const { recorded } = await res.json();
    const link = document.createElement("a");
    link.href = URL.createObjectURL(new Blob([made.text], { type: "application/json" }));
    link.download = made.file_name;
    link.click();
    window.setTimeout(() => URL.revokeObjectURL(link.href), 10_000);
    window.fdaiShowToast?.(recorded
      ? t("내려받았고 감사 이력에 남겼습니다", "Downloaded and recorded in the audit history")
      : t("내려받았지만 데이터베이스가 응답하지 않아 감사 이력에 남기지 못했습니다", "Downloaded, but the database did not answer, so the audit history has no record"));
  }

  /* ---------- Start ---------- */

  function openById(id, trigger) {
    if (!id.startsWith("check:")) return null;
    if (id === "check:file") return openFile(trigger) !== false;
    if (!src.data) return false;
    if (id === "check:code") return openCode(trigger) !== false;
    const c = src.data.checks.find((x) => `check:${x.id}` === id);
    return Boolean(c) && openCheck(c, trigger) !== false;
  }

  function show() {
    if (src.status === "idle") load();
  }

  // The short state for the question to the chat.
  const promptFacts = () => (src.data ? [`${t("상태 코드", "Status code")}=${src.data.code.text}`, ...src.data.checks.filter((c) => c.state !== "ok").map((c) => `${words(c.name)}=${mark(c.state).text} (${words(c.reason)})`)] : []);

  function start() {
    if (!byId("slHealthList")) return;
    const again = byId("slHealthReload");
    again.addEventListener("click", async () => {
      if (again.getAttribute("aria-busy") === "true") return;
      again.setAttribute("aria-busy", "true");
      try {
        await load({ again: true });
      } catch (_e) {
        window.fdaiShowToast?.(t("다시 점검하지 못했습니다. 이전 결과를 보여 드립니다.", "The check could not run again. The earlier result is shown."));
      } finally {
        again.removeAttribute("aria-busy");
      }
    });
    byId("slHealthFile").addEventListener("click", (ev) => openFile(ev.currentTarget));
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => { if (src.status !== "idle") draw(); }));
  }

  window.fdaiSelfHealth = { openById, show, promptFacts };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
