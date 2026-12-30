// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // ---- settings of the monitoring itself: what is allowed, and from which number it alerts ----
    // Everything here used to need Terraform or a file. Being seen allows nothing: a person picks it.
    const SETTING = {
      egress_address: { name: ["외부 주소", "Internet addresses"], hint: "api.example.com", form: ["도메인 이름, IP 주소, IP 대역(/16까지)", "A domain name, an IP address or a range up to /16"] },
      ai_model: { name: ["AI 모델과 최대 용량", "AI models and their largest capacity"], hint: "model-name", form: ["배포에 쓰는 모델 이름", "The model name of the deployment"] },
      ai_sku: { name: ["AI 배포 방식(SKU)", "AI deployment types (SKU)"], hint: "GlobalStandard", form: ["배포 방식 이름. 하나라도 등록하면 나머지 방식은 알립니다.", "The name of the type. Once one is listed, every other type is reported."] },
      ai_subscription: { name: ["AI를 써도 되는 구독", "Subscriptions that may use AI"], hint: "00000000-0000-0000-0000-000000000000", form: ["구독 ID", "The subscription ID"] },
      ai_region: { name: ["AI를 써도 되는 지역", "Regions that may use AI"], hint: "koreacentral", form: ["Azure 지역 이름", "The Azure region name"] },
      emergency_account: { name: ["비상 계정", "Emergency accounts"], hint: "emergency@example.com", form: ["로그인할 때 쓰는 주소", "The address used to sign in"] },
      slot_name: { name: ["앱 배포 슬롯", "App deployment slots"], hint: "staging", form: ["슬롯 이름", "The slot name"] },
      web_job: { name: ["앱의 WebJob", "WebJobs of apps"], hint: "nightly-report", form: ["WebJob 이름", "The WebJob name"] },
      key_vault_caller: { name: ["Key Vault를 읽는 계정", "Accounts that read Key Vault"], hint: "00000000-0000-0000-0000-000000000000", form: ["계정의 개체 ID", "The object ID of the account"] },
    };
    const SETTING_GROUP = {
      egress: { kinds: ["egress_address"], lead: ["평소에 쓰는 외부 주소를 고르면 그 주소와의 통신은 알리지 않습니다.", "Pick the internet addresses you normally use. Traffic with them is no longer reported."],
        notes: [["이름을 허용하면 그 아래 주소도 함께 허용됩니다.", "많은 데이터가 한꺼번에 나가면 허용한 주소라도 알립니다."], ["Allowing a name also allows the names below it.", "A large transfer is reported even to an allowed address."]] },
      ai: { kinds: ["ai_model", "ai_sku", "ai_subscription", "ai_region"], lead: ["회사가 승인한 모델과 용량, 구독, 지역을 정하면 그 밖의 AI 배포만 알립니다.", "Set the approved models, capacities, subscriptions and regions. Only other AI deployments are reported."] },
      emergency: { kinds: ["emergency_account"], lead: ["등록한 비상 계정으로 로그인하거나 로그인에 실패하면 긴급으로 알립니다. 평소에는 쓰지 않는 계정만 등록하세요.", "Every sign-in with a registered emergency account, also a failed one, is reported as critical. Register only accounts that nobody uses day to day."] },
      apps: { kinds: ["slot_name", "web_job", "key_vault_caller"], lead: ["평소에 쓰는 배포 슬롯과 WebJob, Key Vault를 읽는 계정을 고르면 나머지만 알립니다.", "Pick the slots, WebJobs and Key Vault readers you normally use. Only others are reported."] },
      limits: { kinds: [], lead: ["알림이 너무 많거나 적으면 기준을 바꾸세요.", "Change the limits when there are too many or too few alerts."] },
    };
    const LIMIT = {
      egress_volume_mb: { name: ["한 번에 나가면 알리는 양(MB)", "Amount leaving at once that alerts (MB)"], why: ["한 번 점검하는 동안 한 곳에서 나간 양입니다. 허용한 주소에도 적용합니다.", "What one source sends in one check. It also applies to allowed addresses."] },
      mass_delete: { name: ["한꺼번에 지우면 알리는 개수", "Deletions at once that alert"], why: ["10분 안에 한 계정이 지운 리소스 수입니다.", "Resources that one account deletes within 10 minutes."] },
      secret_reads: { name: ["비밀을 연달아 읽으면 알리는 횟수", "Secret reads in a row that alert"], why: ["Key Vault에서 짧은 시간에 읽은 횟수입니다.", "Reads from Key Vault in a short time."] },
      log_retention_days: { name: ["감사 기록을 지켜야 하는 날수", "Days that audit records must be kept"], why: ["보관 기간이 이보다 짧은 작업 영역을 알립니다. 보관 기간 자체는 바꾸지 않습니다.", "Workspaces that keep records for less time are reported. The retention itself is not changed."] },
    };
    const CAUTION = {
      ip: ["이름 없이 IP로만 보였습니다. 어디인지 먼저 확인하세요.", "Only the IP address was seen. Check first who owns it."],
      shared: ["누구나 주소를 만들 수 있는 서비스입니다. 우리 회사 주소가 맞는지 확인하세요.", "Anyone can open an address on this service. Check that this one is yours."],
      handover: ["파일이나 메시지를 넘길 때 자주 쓰는 곳입니다. 업무에 쓰는지 확인하세요.", "Often used to hand over files or messages. Check that your work needs it."],
    };
    const settingsNow = () => st.setup?.settings;
    const installed = () => st.live?.deployment_policy;
    const savedOf = (kinds) => (settingsNow()?.saved || []).filter((s) => kinds.includes(s.kind));
    const groupKinds = (group) => (group === "limits" ? [...Object.keys(LIMIT), "work_hours", "work_weekdays_only"] : SETTING_GROUP[group].kinds);
    const settingName = (kind, name, amount) => `${esc(kind === "key_vault_caller" || kind === "ai_subscription" ? accountName(name) : name)}${amount ? ` · ${T(`용량 ${num(amount)}까지`, `up to ${num(amount)}`)}` : ""}`;
    const mega = (bytes) => (bytes >= 1048576 ? `${num(Math.round(bytes / 1048576))} MB` : bytes >= 1024 ? `${num(Math.round(bytes / 1024))} KB` : "");
    const ownerOnly = () => (settingsNow().may_change ? "" : `<p>${T("콘솔 소유자만 바꿀 수 있습니다. 소유자에게 이 화면의 링크를 보내세요.", "Only a Console Owner can change this. Send the link of this screen to an Owner.")}</p>${actions(['data-job="link"', T("링크 복사", "Copy the link")])}`);
    const savedBy = (s) => `${esc(s.actor_name || accountName(s.actor_id || ""))} · ${when(s.at_ms)}`;
    const undoSetting = (s, label) => (settingsNow().may_change ? `<button type="button" class="rx-link" data-job="setting-undo" data-kind="${esc(s.kind)}" data-name="${esc(s.name)}" data-amount="${esc(s.amount ?? "")}">${label}</button>` : "");

    function candidateLine(c) {
      const s = settingsNow(), about = [T(`알림 ${num(c.alerts)}건`, many(c.alerts, "alert")), T(`마지막 ${ago(c.last_ms)}`, `last ${ago(c.last_ms)}`), String(c.resource || "").split("/").pop(), mega(c.bytes)].filter(Boolean).map(esc).join(" · ");
      const hints = [c.caution && tx(CAUTION[c.caution]), c.is_new && T("최근 3일 안에 처음 보였습니다. 정상인지 먼저 확인하세요.", "First seen within the last three days. Check first that it is expected.")].filter(Boolean);
      return `<label class="rx-choice rx-work"><input type="checkbox" name="setting" value="${esc(JSON.stringify({ kind: c.kind, name: c.name, amount: c.amount }))}"${s.may_change ? "" : " disabled"}><span><b>${settingName(c.kind, c.name, c.amount)}</b><small>${about}</small>${hints.map((h) => `<small class="is-warn">${h}</small>`).join("")}</span></label>`;
    }
    function settingsBody(o) {
      const group = o.setup, plan = SETTING_GROUP[group], s = settingsNow();
      if (!st.setup) return loading();
      if (!s) return unread();
      if (group === "limits") return limitsBody(plan, s);
      const several = plan.kinds.length > 1, set = installed(), open = s.candidates.filter((c) => plan.kinds.includes(c.kind)), kept = savedOf(plan.kinds);
      const offer = open.length
        ? `<form data-send="setting" data-group="${group}">${plan.kinds.filter((k) => open.some((c) => c.kind === k)).map((k) => `<h4>${several ? tx(SETTING[k].name) : T(`최근 ${s.look_back_days}일 알림에 나온 주소`, `Addresses in the alerts of the last ${s.look_back_days} days`)}</h4>${open.filter((c) => c.kind === k).map(candidateLine).join("")}`).join("")}
          ${s.candidates_left_out ? `<p>${T("많아서 일부만 보여 줍니다. 먼저 나온 것을 처리하면 이어서 나옵니다.", "Only some are shown. The rest follow when these are answered.")}</p>` : ""}
          ${s.may_change ? `<div class="rx-act"><button type="submit" class="rx-btn is-main">${T("고른 것 허용", "Allow the selected")}</button><button type="button" class="rx-btn" data-job="setting-none" data-group="${group}">${T("허용할 것 없음", "Nothing to allow")}</button>${savedLine}</div>` : ""}</form>`
        : group === "emergency" ? "" : `<p>${T(`최근 ${s.look_back_days}일 알림에는 새로 허용할 만한 것이 없습니다.`, `The alerts of the last ${s.look_back_days} days hold nothing new to allow.`)}</p>`;
      const review = !open.length && s.may_change && !s.reviewed[group] ? actions([`data-job="setting-none" data-group="${group}"`, group === "emergency" ? T("비상 계정 없음", "No emergency accounts") : T("확인했습니다", "Reviewed")]) + savedLine : "";
      const add = s.may_change ? `<details data-keep="add"${group === "emergency" && !kept.length ? " open" : ""}><summary>${T("직접 추가", "Add by hand")}</summary><form class="rx-form" data-send="setting-add" data-group="${group}">
          ${several ? `<label>${T("종류", "Kind")}<select name="kind">${plan.kinds.map((k) => `<option value="${k}">${tx(SETTING[k].name)}</option>`).join("")}</select></label>` : ""}
          <label>${T("이름", "Name")}<input name="name" required maxlength="200" autocomplete="off" spellcheck="false" placeholder="${esc(SETTING[plan.kinds[0]].hint)}"></label>
          ${group === "ai" ? `<label data-amount>${T("최대 용량", "Largest capacity")}<input name="amount" type="number" min="1" max="${s.limits.ai_model[1]}" value="100"></label>` : ""}
          <p data-form>${tx(SETTING[plan.kinds[0]].form)}</p>
          <div class="rx-act is-inline"><button type="submit" class="rx-btn">${T("추가", "Add")}</button>${savedLine}</div></form></details>` : "";
      const keptList = kept.length ? `<h4>${group === "emergency" ? T("등록한 계정", "Registered accounts") : T("콘솔에서 허용한 것", "Allowed in the Console")}</h4><ul class="rx-res rx-kept">${kept.map((k) => `<li><b>${settingName(k.kind, k.name, k.amount)}</b><span>${several ? `${tx(SETTING[k.kind].name)} · ` : ""}${savedBy(k)}</span>${undoSetting(k, T("되돌리기", "Undo"))}</li>`).join("")}</ul>` : "";
      const fixed = plan.kinds.flatMap((k) => (set?.lists[k] || []).map((x) => (Array.isArray(x) ? [k, x[0], x[1]] : [k, x]))), hidden = plan.kinds.reduce((n, k) => n + (set?.account_counts[k] || 0), 0), total = fixed.length + hidden;
      const fixedList = total ? `<details data-keep="installed"><summary>${set.from_deployment ? T(`설치할 때 등록한 것 ${num(total)}개`, `${num(total)} set at installation`) : T(`FDAI가 처음부터 허용한 것 ${num(total)}개`, `${num(total)} allowed by FDAI from the start`)}</summary>${fixed.length ? `<ul class="rx-res rx-kept">${fixed.map(([k, name, amount]) => `<li><b>${settingName(k, name, amount)}</b>${several ? `<span>${tx(SETTING[k].name)}</span>` : ""}</li>`).join("")}</ul>` : ""}${hidden ? `<p>${T(`계정 ${num(hidden)}개는 이름을 표시하지 않습니다.`, `${many(hidden, "account")} without the names.`)}</p>` : ""}<p>${T("콘솔에서 허용한 것과 함께 적용합니다. 여기서는 뺄 수 없습니다.", "They apply together with what is allowed in the Console, and cannot be removed here.")}</p></details>` : "";
      const azure = group === "egress" && set?.from_deployment ? T("설치할 때 만든 Azure 경보 규칙은 설치할 때의 목록만 씁니다. 그 경보는 여기서 허용해도 계속 올 수 있습니다.", "The alert rule that the installation made in Azure uses only the list of the installation. Its alerts can still come after you allow an address here.") : "";
      const notes = [...(plan.notes ? T(...plan.notes) : []), azure].filter(Boolean);
      return lead(tx(plan.lead)) + ownerOnly() + offer + (group === "emergency" ? add + review : review + add) + keptList + fixedList + (notes.length ? `<h4>${T("알아 둘 점", "Good to know")}</h4><ul class="rx-steps">${notes.map((n) => `<li>${n}</li>`).join("")}</ul>` : "") + settingFoot() + affects(o.raw.causes);
    }
    const settingFoot = () => `<p class="rx-foot">${T("1분 안에 적용되고 FDAI를 업데이트해도 그대로 남습니다. 바꾼 내용은 감사 기록에 남습니다.", "It applies within a minute and stays after an update of FDAI. Every change is kept in the audit log.")} <a href="/evidence/audit">${T("감사 기록", "Audit log")}</a></p>`;

    const hour = (n) => `${String(n).padStart(2, "0")}:00`;
    function limitsBody(plan, s) {
      const set = installed(), use = (k) => savedOf([k])[0], base = (k) => set?.numbers[k], lock = s.may_change ? "" : " disabled";
      const now = (k) => use(k)?.amount ?? base(k) ?? "";
      const source = (k, show = num) => {
        const mine = use(k), first = base(k);
        const was = first == null ? "" : set.from_deployment ? T(`설치할 때 정한 값 ${show(first)}`, `Set at installation: ${show(first)}`) : T(`기본값 ${show(first)}`, `Default: ${show(first)}`);
        return mine ? `<small>${T(`콘솔에서 정한 값(${show(mine.amount)})을 씁니다.`, `Uses the value from the Console (${show(mine.amount)}).`)}${was ? ` ${was}.` : ""} ${savedBy(mine)} ${undoSetting(mine, T("처음 값으로", "Use the first value"))}</small>` : was ? `<small>${was}</small>` : "";
      };
      const field = ([k, l]) => `<label>${tx(l.name)}<input type="number" name="${k}" min="${s.limits[k][0]}" max="${s.limits[k][1]}" step="1" value="${now(k)}" data-was="${now(k)}"${lock}><small>${tx(l.why)}</small></label>${source(k)}`;
      const hours = now("work_hours"), times = (name, from, to, value) => `<select name="${name}"${lock} aria-label="${name === "start" ? T("시작", "Start") : T("끝", "End")}">${value === "" ? `<option value=""></option>` : ""}${Array.from({ length: to - from + 1 }, (_, i) => from + i).map((n) => `<option value="${n}"${n === value ? " selected" : ""}>${hour(n)}</option>`).join("")}</select>`;
      const span = (n) => `${hour(Math.floor(n / 100))}~${hour(n % 100)}`, days = now("work_weekdays_only");
      return lead(tx(plan.lead)) + ownerOnly() + `<form class="rx-form" data-send="limits">${Object.entries(LIMIT).map(field).join("")}
        <div class="rx-hours"><span>${T("업무 시간(한국 시간)", "Working hours (Korea time)")}</span><div>${times("start", 0, 23, hours === "" ? "" : Math.floor(hours / 100))}<i>~</i>${times("end", 1, 24, hours === "" ? "" : hours % 100)}</div><small>${T("이 시간 밖에 준 특권 역할은 등록한 계정이 줬더라도 알립니다.", "A privileged role granted outside these hours is reported even when a registered account grants it.")}</small></div><input type="hidden" name="work_hours" data-was="${hours}">${source("work_hours", span)}
        <label>${T("쉬는 날", "Days off")}<select name="work_weekdays_only" data-was="${days}"${lock}>${days === "" ? `<option value=""></option>` : ""}<option value="1"${days === 1 ? " selected" : ""}>${T("토요일과 일요일은 업무 시간이 아님", "Saturday and Sunday are no working days")}</option><option value="0"${days === 0 ? " selected" : ""}>${T("매일 같은 업무 시간", "The same hours every day")}</option></select></label>${source("work_weekdays_only", (n) => (n ? T("주말 제외", "without weekends") : T("매일", "every day")))}
        ${s.may_change ? `<div class="rx-act"><button type="submit" class="rx-btn is-main">${T("바꾼 값 저장", "Save the changes")}</button>${savedLine}</div>` : ""}</form>` + settingFoot();
    }
    async function saveSettings(group, items, keep) {
      const saved = await call(`${GOV}monitoring-settings`, "POST", { group, items, keep });
      if (saved.persisted !== true) throw new ApiError(503, "setting_not_saved");
      forget("setup");
      await loadSetup();
      again();
      return saved.changed;
    }
    /** The help next to the name follows the chosen kind. */
    document.addEventListener("change", (e) => {
      const form = e.target.name === "kind" && e.target.closest('form[data-send="setting-add"]');
      if (!form) return;
      const kind = SETTING[e.target.value];
      form.elements.name.placeholder = kind.hint;
      form.querySelector("[data-form]").textContent = tx(kind.form);
      const amount = form.querySelector("[data-amount]");
      if (amount) amount.hidden = e.target.value !== "ai_model";
    });
