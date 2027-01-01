// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The detail of the chosen row. `body(o, put)` writes the panel; details from the server arrive in a second call of `put`.
    /** Drops the note with live counts that the server adds, and the internal names of the repair steps. */
    const clean = (t) => String(t || "").replace(/\s*\[(실제 운영 평가|Live eva)[\s\S]*$/, "").replace(/(HIL 승인을 거치는 )?`?remediate\.[a-z-]+`?( 조치를 통해| 교정 템플릿을 통해| 템플릿을 통해|를 통해| 조치로| 및| 조치 및|로)?\s*/g, (all) => (isEn() ? all : "")).trim();
    const first = (t) => (clean(t).match(isEn() ? /^[\s\S]*?\.(?=\s|$)/ : /^[\s\S]*?다\.(?=\s|$)/) || [clean(t)])[0];
    const part = (title, html) => (html ? `<h4>${title}</h4><p>${html}</p>` : "");
    const lead = (html) => (html ? `<p class="rx-lead">${html}</p>` : "");
    const mono = (l) => (l?.length ? `<span class="rx-cves">${l.map((x) => `<code>${esc(x)}</code>`).join(" ")}</span>` : "");
    const facts = (pairs) => { const l = pairs.filter(([, v]) => v); return l.length ? `<details data-keep="facts"><summary>${T("세부 정보", "More details")}</summary><dl>${l.map(([k, v]) => `<dt>${k}</dt><dd>${v}</dd>`).join("")}</dl></details>` : ""; };
    const outside = (url, label) => (/^https:/.test(url || "") ? `<a href="${esc(encodeURI(decodeURI(url)))}" target="_blank" rel="noopener">${label}</a>` : "");
    const conditions = (d) => (d?.check_logic_body ? `<details><summary>${T("검사 조건 원문", "Check as written")}</summary><div class="rx-code" tabindex="0">${esc(String(d.check_logic_body).slice(0, 6000))}</div></details>` : "");
    const loading = () => `<p class="rx-wait">${T("불러오는 중", "Loading")}</p>`;
    const unread = () => `<p>${T("불러오지 못했습니다.", "Could not be loaded.")} <button type="button" class="rx-link" data-job="again">${T("다시 시도", "Try again")}</button></p>`;
    const techniques = (l) => l.map((m) => outside(`https://attack.mitre.org/techniques/${m.split(".").join("/")}/`, `${esc(m)} ${MITRE[m] || ""}`)).join("<br>");
    /** Where a missing setting is made: a page of the console, or a text to run or enter elsewhere. */
    const fixOf = (e) => {
      const f = e.fix || {}, label = esc(said(f.label_ko, f.label_en));
      if (f.kind === "link" && /^\/(?!\/|governance\/rules)/.test(f.href || "")) return `<p><a class="rx-btn" href="${esc(f.href)}">${label}</a></p>`;
      return f.kind === "instruction" ? `<p>${rich(said(f.copy_ko, f.copy_en))}</p>${/^https:\/\/entra\.microsoft\.com(\/|$)/.test(f.href || "") ? `<p>${outside(f.href, label)}</p>` : ""}` : "";
    };
    const actions = (...buttons) => { const l = buttons.filter(Boolean); return l.length ? `<div class="rx-act">${l.map(([attribute, label], i) => `<button type="button" class="rx-btn${i ? "" : " is-main"}" ${attribute}>${label}</button>`).join("")}</div>` : ""; };
    const where = () => window.FdaiParts?.where, subOf = (id) => where()?.subscription(id) || "";
    /** One subscription is said once above the list. With several, every resource says its own. */
    const subsOf = (list) => [...new Set(list.map((h) => subOf(h.id ?? h.resource_id)).filter(Boolean))];
    const subPart = (list) => { const subs = subsOf(list); return part(T("구독", "Subscription"), subs.slice(0, 3).map(esc).join(", ") + (subs.length > 3 ? T(` 외 ${subs.length - 3}개`, ` and ${subs.length - 3} more`) : "")); };
    /** What runs in a cluster is named by its cluster and namespace, everything else by its resource group. */
    const groupOf = (h) => {
      const at = /\/managedClusters\/([^/]+)\/kubernetes\//i.exec(h.id || ""), group = /\/(?:resourceGroups|resource-group)\/([^/]+)\//i.exec(h.id || "");
      return at ? [at[1], h.namespace].filter(Boolean).join(" / ") : group ? group[1] : "";
    };
    const openMark = (h) => (h.internet ? `<em class="vx-open">${T("인터넷에 열림", "Open to the internet")}</em>` : "");
    const placeText = (h, several) => [h.group && h.group !== h.name ? h.group : "", several && !where()?.isSubscription(h.id) ? subOf(h.id) : ""].filter(Boolean).map(esc).join(" · ");
    const place = (several) => (h) => { const said = placeText(h, several); return `<li>${pic(azIcon(h.type, h.id, h.name) || (h.id && !h.group ? SUB_ICON : GENERIC))}<b>${esc(h.id && where()?.isSubscription(h.id) ? where().nameOf(h.id) || h.name : h.name)}</b>${openMark(h)}${said ? `<span>${said}</span>` : ""}</li>`; };
    /** The affected resources: six at once, the rest behind a button, with a search when there are many. */
    const placeList = (title, list, total, subsSaid) => {
      if (!list.length) return "";
      const rest = list.slice(6), line = place(subsOf(list).length > 1), named = list.every((h) => where()?.isSubscription(h.id));
      return `${named || subsSaid ? "" : subPart(list)}<h4>${title}</h4><ul class="rx-res">${list.slice(0, 6).map(line).join("")}</ul>${rest.length ? `<details><summary>${T(`${num(rest.length)}개 더 보기`, `Show ${num(rest.length)} more`)}</summary>${list.length > 15 ? `<input class="rx-nf" type="search" placeholder="${T("이름 찾기", "Find a name")}" aria-label="${T("대상 이름 찾기", "Find a resource by name")}">` : ""}<ul class="rx-res">${rest.map(line).join("")}</ul></details>` : ""}${total > list.length ? `<p class="rx-rest">${T(`외 ${num(total - list.length)}개`, `and ${num(total - list.length)} more`)}</p>` : ""}`;
    };
    /** The subscriptions and resources of an Azure notice. What Azure does not name is said, not guessed. */
    const noticeScope = (e) => {
      const it = e.affected || {}, subs = (e.subscriptions || []).map((id) => ({ id, name: T("이름을 읽지 못한 구독", "Subscription without a recorded name") }));
      const hits = (it.resources || []).map((r) => { const p = r.ref.split("/"); return { id: r.ref, name: p[p.length - 1], group: p[2] || "", type: p.length > 5 ? `${p[4]}/${p[5]}` : "" }; });
      const none = { none: T("Azure가 영향받는 리소스를 알려 주지 않았습니다.", "Azure did not say which resources are affected."), restricted: T("Azure가 리소스를 보여 주지 않았습니다. 별도 권한이 있어야 볼 수 있습니다.", "Azure did not show the resources. An extra Azure role is needed to see them.") }[it.resource_state] || T("리소스 목록을 불러오지 못했습니다.", "The list of resources could not be read.");
      const away = Number(it.outside_count) || 0;
      return placeList(T(`영향받는 구독 ${subs.length}개`, `Affected subscriptions: ${subs.length}`), subs, subs.length)
        + part(T("영향받는 서비스", "Affected services"), (it.services || []).map(esc).join(", ")) + part(T("영향받는 지역", "Affected regions"), (it.regions || []).map(esc).join(", ") + (it.region_count > (it.regions || []).length ? T(` 외 ${it.region_count - it.regions.length}곳`, ` and ${it.region_count - it.regions.length} more`) : ""))
        + (hits.length ? placeList(T(`영향받는 리소스 ${num(it.resource_count)}개`, `Affected resources: ${num(it.resource_count)}`), hits, it.resource_count, true) + (away ? `<p class="rx-rest">${T(`FDAI가 보지 않는 리소스 그룹에도 ${away}개`, `${away} more in resource groups that FDAI does not watch`)}</p>` : "") : part(T("영향받는 리소스", "Affected resources"), away ? T(`FDAI가 보지 않는 리소스 그룹에 ${away}개`, `${away} in resource groups that FDAI does not watch`) : none));
    };
    /** The rules behind an item, each with its switch. */
    const checksOf = (ids, az = []) => {
      const l = ids.map(byId).filter(Boolean).map((x) => `<li><button type="button" class="rx-link" data-rule="${esc(x.id)}">${esc(ruleName(x))}</button>${switchOf(x, true)}</li>`).concat(az.map((f) => `<li><button type="button" class="rx-link" data-rule="${esc(f.id)}">${esc(T(koName(f.title), "") || plainName(f.title))}</button><span>${esc(f.source)}</span></li>`));
      return l.length ? `<h4>${T("찾은 규칙", "Found by")}</h4><ul class="rx-res rx-checks">${l.join("")}</ul>` : "";
    };
    const outcome = (x) => {
      if (!x.on) return T("꺼져 있어 검사하지 않습니다.", "It is off, so nothing is checked.");
      if (x.base === "none") return T("확인할 리소스가 없거나 아직 확인하지 않았습니다.", "There is nothing to check, or it has not been checked yet.");
      const at = x.at ? T(` (${ago(x.at)} 확인)`, ` (checked ${ago(x.at)})`) : "";
      if (x.checked) return T(`리소스 ${num(x.checked)}개 중 ${num(x.violated)}개 조치 필요`, `${num(x.violated)} of ${many(x.checked, "resource")} need a fix`) + at;
      return (x.violated ? T(`리소스 ${num(x.violated)}개 조치 필요`, `${many(x.violated, "resource needs", "resources need")} a fix`) : T("문제가 없습니다", "No problem was found")) + at;
    };
    const ruleDetails = new Map();
    const ruleDetail = (id) => { if (!ruleDetails.has(id)) ruleDetails.set(id, read(`${GOV}rules/${encodeURIComponent(id)}`).then((d) => d.rule || {}, (e) => { ruleDetails.delete(id); throw e; })); return ruleDetails.get(id); };
    const historyList = (d) => (d.changes.length ? `<ul class="rx-res rx-hist">${d.changes.map((e) => `<li><b>${esc(person(e))}</b><span>${when(e.at_ms)}<br>${onOff(e.before)} → ${onOff(e.after)}</span></li>`).join("")}</ul>` : `<p>${T("바꾼 적이 없습니다.", "Never changed.")}</p>`);
    async function fillHistory(id) {
      const html = await read(`${GOV}rules/changes?limit=5&rule_id=${encodeURIComponent(id)}`).then(historyList, () => `<p>${T("기록을 불러오지 못했습니다.", "The log could not be loaded.")}</p>`);
      const slot = root.querySelector(`[data-history="${CSS.escape(id)}"]`);
      slot?.replaceChildren(...nodesOf(html));
    }

    // ---- forms ----
    const note = (label, need) => `<label class="rx-memo">${label}<textarea name="note" rows="3" maxlength="1000"${need ? ` required minlength="8"` : ""}></textarea></label>`;
    const choiceRows = (choices, many_) => choices.map((c) => `<label class="rx-choice"><input type="${many_ ? "checkbox" : "radio"}" name="choice" value="${esc(c.code)}"><span>${esc(tx(ANSWER[c.code]) || said(c.title_ko, c.title_en) || c.code)}</span></label>`).join("");
    const sendRow = (label, cancel) => `<div class="rx-act"><button type="submit" class="rx-btn is-main">${label}</button>${cancel ? `<button type="button" class="rx-btn" data-form="">${T("취소", "Cancel")}</button>` : ""}<p class="rx-said" aria-live="polite"></p></div>`;
    /** The answer form of one control, CVE, or early check. `key` and `control` name it to the server. */
    const answerForm = (key, control, choices, legend = T("현재 상태", "Current state")) => {
      const list = choices?.length ? choices : COMMON_ANSWERS.map((code) => ({ code })), several = !list.every((c) => ANSWER[c.code]);
      return `<form data-send="answer" data-key="${esc(key)}" data-control="${esc(control)}"><fieldset class="rx-set"><legend>${several ? T("하고 있는 것을 모두 고르세요", "Choose everything you do") : legend}</legend>${choiceRows(list, several)}</fieldset>${note(T("메모와 근거 문서 (선택)", "Notes and evidence (optional)"))}<div class="rx-act"><button type="submit" class="rx-btn is-main">${T("답변 저장", "Save the answer")}</button><button type="button" class="rx-btn" data-job="chat">${T("채팅으로 답하기", "Answer in chat")}</button><p class="rx-said" aria-live="polite"></p></div></form>`;
    };
    const savedAnswer = (interview) => {
      const codes = interview?.selected_choices || [];
      if (!codes.length) return "";
      return part(T("저장한 답변", "Saved answer"), `${codes.map((c) => esc(tx(ANSWER[c]) || c)).join(", ")}${interview.note ? `<br>${esc(interview.note)}` : ""}${interview.answered_at || interview.recorded_at ? `<br>${when(interview.answered_at || interview.recorded_at)}` : ""}`);
    };
    // What came out of the newest "check again" of the rules behind a problem.
    const rechecksOf = (o) => o.rules.map((id) => ({ id, ...st.ix?.rechecks?.[id] })).filter((r) => r.state);
    const recheckWaits = (o) => rechecksOf(o).some((r) => r.state === "waiting");
    const NOT_CHECKED = {
      azure_not_read: ["Azure를 새로 읽지 못해 다시 확인하지 못했습니다. FDAI의 Azure 읽기 권한과 연결을 확인하세요.", "Azure could not be read, so nothing was checked again. Check FDAI's read access and connection to Azure."],
      rules_not_checked: ["Azure는 새로 읽었지만 규칙 검사를 하지 못했습니다. 설정 화면의 진단에서 상태를 확인하세요.", "Azure was read again, but the rules could not be checked. See the diagnostics in the settings."],
      nothing_to_judge: ["이 규칙은 꺼져 있거나 대상 리소스가 없어 확인할 것이 없습니다.", "This rule is off or has no resources, so there was nothing to check."],
    };
    const recheckSays = (o) => {
      const all = rechecksOf(o), sum = (key) => all.reduce((n, r) => n + (r[key] || 0), 0);
      if (!all.length) return "";
      if (recheckWaits(o)) return T("Azure에서 다시 읽고 있습니다. 몇 분 걸릴 수 있습니다. 이 창을 닫아도 계속합니다.", "Reading from Azure again. This can take a few minutes and goes on when you close this panel.");
      if (all.some((r) => r.state === "no_answer")) return T("다시 확인을 요청했지만 답이 오지 않았습니다. 다시 요청하세요.", "The check was requested, but no answer came. Request it again.");
      const at = when(Math.max(...all.map((r) => Date.parse(r.answered_at) || 0))), failed = all.find((r) => r.state === "not_checked");
      if (failed && !all.some((r) => r.state !== "not_checked")) return `${at} · ${tx(NOT_CHECKED[failed.reason] || NOT_CHECKED.rules_not_checked)}`;
      // The live guard names its result in the list only.
      const bad = sum("violated") + all.filter((r) => r.state === "read_again").reduce((n, r) => n + (byId(r.id)?.violated || 0), 0);
      const undecided = sum("undecided"), old = Math.max(0, ...all.map((r) => r.settings_not_read || 0));
      return [
        bad ? T(`${at}에 다시 확인했습니다. 아직 ${num(bad)}곳에 문제가 있습니다.`, `Checked again at ${at}. The problem is still there in ${many(bad, "place")}.`)
          : undecided ? T(`${at}에 다시 확인했습니다. 문제는 보이지 않습니다.`, `Checked again at ${at}. No problem was seen.`)
          : T(`${at}에 다시 확인했습니다. 문제가 없습니다.`, `Checked again at ${at}. There is no problem.`),
        undecided && T(`${num(undecided)}곳은 값을 읽지 못해 판단하지 못했습니다.`, `${many(undecided, "place")} could not be judged because a value is missing.`),
        old && T(`${num(old)}곳은 Azure가 새 값을 주지 않아 전에 읽은 값으로 판단했습니다.`, `Azure gave no new value for ${many(old, "place")}, so the earlier value was used.`),
      ].filter(Boolean).join(" ");
    };
    const exemptionRule = (o) => o.rules.map(byId).find((x) => x?.exempt && st.ix.hits[x.id]?.length);
    const exemptionForm = (o) => {
      const x = exemptionRule(o), hits = st.ix.hits[x.id];
      return `<form class="rx-form" data-send="exempt" data-rule-id="${esc(x.id)}"><h4>${T("예외 신청", "Request an exemption")}</h4><label>${T("대상", "Resource")}<select name="target">${hits.map((h) => option(h.id, h.group ? `${h.name} (${h.group})` : h.name)).join("")}</select></label><label>${T("기간", "How long")}<select name="days">${[7, 30, 90].map((d) => option(String(d), T(`${d}일`, `${d} days`), "30")).join("")}</select></label>${note(T("이유", "Reason"), true)}${sendRow(T("예외 등록", "Register"), true)}</form>`;
    };

    // ---- one builder for each kind of row ----
    const ruleFacts = (x) => [[T("원래 이름", "Original name"), esc(x.n)], [T("규칙 ID", "Rule ID"), esc(x.id)], [T("심각도", "Severity"), sevName(x.sev)], [T("출처", "Source"), esc(sourceName(x))], [T("리소스 종류", "Resource type"), esc(x.t)]];
    const controlFacts = (o, c) => [
      [T("설명", "Description"), esc(said(c.rationale_ko, c.rationale))], [T("표준", "Standard"), esc(tx(STANDARD[o.fw]) || o.fw)], [T("영역", "Area"), esc(areaOf(c))],
      [T("확인 방법", "How it is checked"), { automated: T("자동", "Automatically"), semi_automated: T("일부 자동", "Partly automatically"), manual: T("직접 답변", "By your answer") }[c.automation_tier]],
      [T("대상이 아닌 이유", "Why it does not apply"), c.assessment_state === "not_in_scope" ? esc(said(c.observation_evidence?.scope_reason_ko, c.observation_evidence?.scope_reason_en)) : ""], [T("담당", "Agent"), esc(c.owner_slot)], [T("함께 맞추는 기준", "Also covers"), mono((c.crosswalk || []).map((x) => (typeof x === "string" ? x : x.id || x.control_id || "")).filter(Boolean))],
      [T("마지막 확인", "Last check"), c.observation_evidence?.last_checked_at ? ago(Date.parse(c.observation_evidence.last_checked_at)) : ""], [T("원문", "Original text"), outside(c.source_url, T("출처 열기", "Open the source"))], [T("기준 ID", "Control ID"), esc(c.control_id)],
    ];
    const matched = (c, verdict) => (c.observation_evidence?.matched_resources || []).filter((m) => !verdict || m.verdict === verdict).map((m) => ({ id: m.resource_id, name: m.name, type: m.resource_type, group: m.resource_group === "subscription-root" ? "" : m.resource_group }));
    const controlBody = (o, c) => {
      const a = c.auto_prefill || {}, n = (a.compliant || 0) + (a.violated || 0), choices = c.interview_request?.choices || c.choices, state = o.state || resultOf(c), told = c.assessment_state === "operator_interviewed";
      const says = { ok: T("기준을 충족합니다.", "The standard is met."), bad: T("기준에 맞지 않는 항목이 있습니다.", "Something does not meet the standard."), out: T("내 환경에 해당 리소스가 없습니다.", "Your environment has no such resource."), wait: T("필요한 자료가 연결되면 자동으로 확인합니다.", "It is checked automatically once its data is connected."), ask: "", none: T("아직 확인하지 않았습니다.", "Not checked yet.") }[state];
      const toldSays = { ok: T("기준을 충족한다고 답했습니다.", "The answer says the standard is met."), bad: T("아직 다 맞추지 못했다고 답했습니다.", "The answer says the standard is not fully met yet."), out: T("해당하지 않는다고 답했습니다.", "The answer says it does not apply."), none: T("답변만으로는 충족하는지 알 수 없습니다.", "The answer alone does not say whether the standard is met.") }[state];
      const answer = answerForm(c.framework || o.fw, c.control_id || c.id, choices), given = savedAnswer(c.interview);
      const form = state === "ask" ? answer : state === "out" && !given ? "" : `<details data-keep="answer"><summary>${given ? T("답변 고치기", "Change the answer") : T("직접 답하기", "Answer it yourself")}</summary>${answer}</details>`;
      return lead(told ? toldSays : says) + given + (n ? part(T("확인 결과", "Result"), T(`리소스 ${num(n)}개 중 ${num(a.violated)}개 개선 필요`, `${num(a.violated)} of ${many(n, "resource")} need work`)) : "")
        + placeList(T("개선할 리소스", "Resources to improve"), matched(c, "violated"), a.violated) + checksOf(c.rule_ids || []) + form
        + (state === "ask" ? placeList(T("확인한 리소스", "Checked resources"), matched(c), 0) : "") + facts([[T("묻는 이유", "Why you are asked"), esc(said(c.interview_request?.reason_unobservable_ko, c.interview_request?.reason_unobservable_en))], ...controlFacts(o, c)]);
    };
    const cveBody = (c, use) => {
      const kb = [...new Set(`${c.remediation_summary || ""} ${(c.kb_articles || []).join(" ")}`.match(/KB\d+/g) || [])].join(", "), found = c.runtime_detected || use?.services?.some((s) => !s.off), unsure = !found && (!use || use.failed || use.unchecked.length > 0 || use.unread_clusters.length > 0);
      const answer = answerForm("msrc", c.cve_id, c.interview_request?.choices || ["patched_verified", "mitigation_applied", "not_affected_component", "remediation_scheduled"].map((code) => ({ code })), T("직접 확인한 결과", "What you found out")), given = savedAnswer(c.interview);
      const fixes = [...new Set((use?.services || []).flatMap((s) => s.parts).flatMap((p) => p.packages).filter((k) => k.fixed && k.name).map((k) => `${svName(k.name)} ${k.fixed}`))];
      return lead(found ? T("내 환경에서 탐지됐습니다.", "Found in your environment.") : unsure ? T("확인한 곳에서는 나오지 않았습니다. 확인하지 못한 서비스가 있습니다.", "Not found where FDAI could check. Some services could not be checked.") : T("내 환경에서 탐지되지 않았습니다.", "Not found in your environment.")) + (found ? part(T("조치 기한", "Deadline"), T(`발견 후 ${dueText(dueDays(c))} 안에`, `Within ${dueText(dueDays(c))} after it was found`)) : "")
        + part(found ? T("위치", "Where") : T("제품", "Product"), esc(cveWhere(c))) + usingPart(use) + part(T("조치 방법", "What to do"), fixes.length ? T(`${nameList(fixes, 2)} 이상으로 올리세요.${kb ? ` Windows에 설치된 프로그램은 보안 업데이트 ${kb}로도 고칩니다.` : ""}`, `Move to ${nameList(fixes, 2)} or later.${kb ? ` Programs installed on Windows are also fixed by security update ${kb}.` : ""}`) : kb ? T(`보안 업데이트 ${kb}을 설치하세요.`, `Install security update ${kb}.`) : T("보안 수정 버전으로 업데이트하세요.", "Update to a version with the security fix.")) + given
        + (c.interview_request?.status === "open" ? answer : `<details data-keep="answer"><summary>${given ? T("답변 고치기", "Change the answer") : T("직접 답하기", "Answer it yourself")}</summary>${answer}</details>`)
        + facts([["CVE", esc(c.cve_id)], [T("원래 이름", "Original name"), esc(said(c.title, c.title_en))], [T("심각도", "Severity"), `${rated(c, sevName(c.severity))}${c.cvss_base_score ? `, CVSS ${esc(c.cvss_base_score)}` : ""}`], [T("공개일", "Published"), esc(String(c.release_date || "").slice(0, 10))], [T("악용 여부", "Attacks"), c.cisa_kev ? T("실제 악용 확인", "Used in real attacks") : T("확인된 악용 없음", "None known")], [T("CISA 조치 기한", "Deadline of CISA"), esc(String(c.kev_due_date || "").slice(0, 10))], [T("영향 받는 제품", "Affected products"), (c.affected_products || []).slice(0, 10).map(esc).join("<br>")], [T("원래 설명", "Original description"), esc(said(c.remediation_summary, c.remediation_summary))], [T("CVSS 상세", "CVSS details"), c.cvss_vector ? `<code>${esc(c.cvss_vector)}</code>` : ""], [T("운영 화면", "Operations"), found ? `<a href="/operations/vulnerability-risk">${T("노출 위험에서 보기", "See exposure risk")}</a>` : ""], [T("출처", "Source"), outside(c.source_url, T("원문 열기", "Open the source"))]]);
    };
    const BODY = {
      fix: fixBody,
      unsure: unsureBody,
      dark: darkBody,
      unkept: unkeptBody,
      gap: gapBody,
      service: serviceBody,
      cause: (o) => { const c = o.raw, plain = GAP[c.code]; return part(T("이대로 두면", "If nothing changes"), plain ? tx(plain[1]) : rich(said(c.summary_ko, c.summary_en))) + part(T("할 일", "What to do"), plain ? tx(plain[2]) : rich(said(c.remediation_ko, c.remediation_en))) + (/\/governance\/rules/.test(c.fix?.href || "") ? "" : fixOf(c)) + `<h4>${T(`영향 받는 관제 ${c.controls.length}개`, `Affects ${many(c.controls.length, "check")}`)}</h4><ul class="rx-res">${c.controls.map((id) => { const w = st.w.find((x) => x.id === id); return `<li><b>${esc(w ? watchTitle(w) : id)}</b></li>`; }).join("")}</ul>${facts([[T("설정 이름", "Setting"), `<code>${esc(c.policy_key)}</code>`], [T("설정 방법", "How to set it"), rich(said(c.remediation_ko, c.remediation_en))]])}`; },
      event: (o) => { const e = o.raw; return part(T("종류", "Kind"), tx(EVENT[e.event_type]) || esc(said(e.type_label_ko, e.type_label_en))) + part(T("시작", "Start"), dayOf(e.impact_start_time)) + part(T("할 일", "What to do"), tx(EVENT_TODO[e.event_type] || EVENT_TODO.ServiceIssue)) + noticeScope(e) + facts([[T("공지 번호", "Notice ID"), esc(e.event_id)], [T("마지막 갱신", "Last update"), when(e.last_update_time)], [T("원문", "Original text"), outside("https://portal.azure.com/#view/Microsoft_Azure_Health/AzureHealthBrowseBlade/~/serviceIssues", "Azure Service Health")]]); },
      exempt: (o) => {
        const e = o.raw, on = e.status === "active", who = (r, f) => r[`${f}_name`] || (r[f] && window.fdaiV1Humanize?.account?.(r[f])) || r[f];
        return part(T("상태", "State"), on ? T("적용 중", "In effect") : T("끝났습니다. 다시 검사합니다.", "Ended. It is checked again.")) + part(T("대상", "Resource"), esc(lastPart(e.target_node_id))) + part(T("이유", "Reason"), esc(e.rationale || e.reason_ko || e.reason)) + part(T("기한", "Until"), e.expires_at_ms ? when(e.expires_at_ms) : "") + (on ? actions(["data-job=\"revoke\"", T("예외 끝내기", "End the exemption")]) : "")
          + facts([[T("규칙", "Rule"), esc(nameOf(e.rule_id))], [T("규칙 ID", "Rule ID"), esc(e.rule_id)], [T("리소스 ID", "Resource ID"), esc(e.target_node_id)], [T("요청한 사람", "Requested by"), esc(who(e, "requested_by"))], [T("승인한 사람", "Approved by"), esc(who(e, "approved_by"))], [T("끝낸 사람", "Ended by"), esc(who(e, "revoked_by"))], [T("예외 ID", "Exemption ID"), esc(e.exemption_id)]]);
      },
      path: (o) => {
        const x = o.raw, road = x.steps.length > 1, cut = esc(x.cut);
        const steps = x.steps.map((n, i) => `<li>${pic(stepIcon(n, x))}<span><b>${esc(n)}</b><small>${[!i && T("인터넷에 열린 곳", "Open to the internet"), i && i === x.steps.length - 1 && T("핵심 자산", "Critical asset"), n === x.cut && road && T("여기를 막으세요", "Block here")].filter(Boolean).join(", ")}</small></span></li>`).join("");
        return part(T("위험", "Risk"), road ? T("인터넷에 열린 곳이 뚫리면 핵심 자산까지 닿을 수 있습니다.", "Whoever breaks into the open entry can get to the critical asset.") : T("로그인 정보가 새면 어디서나 접속할 수 있습니다.", "Whoever gets the sign-in data can connect from anywhere.")) + `<h4>${road ? T("경로", "Way") : T("대상", "Resource")}</h4><ol class="rx-path">${steps}</ol>`
          + part(T("조치 방법", "What to do"), x.act === "remediate.right-size-role" ? T(`${cut}의 권한을 꼭 필요한 만큼만 남기세요.`, `Leave ${cut} only the permissions it needs.`) : T(`${cut}의 공개 접속을 끄거나 방화벽 뒤로 옮기세요.`, `Turn off public access to ${cut} or put it behind a firewall.`)) + (x.n > 1 ? part(T("효과", "Effect"), T(`이 조치로 경로 ${x.n}개가 함께 끊깁니다.`, `This cuts ${x.n} ways at once.`)) : "") + part(T("주의", "Be careful"), T("접속이나 앱이 끊길 수 있으니 쓰는 곳을 먼저 확인하세요.", "Connections or apps can break, so check first who uses it.")) + checksOf(["sub-shield.ap-01"])
          + facts([[T("구독", "Subscription"), esc(x.sub)], [T("공격 기법", "Attack techniques"), techniques(x.mitre)], [T("경로 ID", "Path ID"), esc(x.id)]]);
      },
      link: (o) => { const l = o.raw; return lead(T("이 연결을 의도했는지 확인하세요. 한 구독이 뚫리면 다른 구독으로 이어질 수 있습니다.", "Check whether this link is intended. A break-in to one subscription could spread to the other.")) + part(T("시작", "From"), `${esc(l.from_name)}<br>${esc(l.from_subscription_name)}`) + `<h4>${T(`연결된 곳 ${num(o.to.length)}개`, `Linked to ${many(o.to.length, "place")}`)}</h4><ul class="rx-res">${o.to.map((t) => `<li>${pic(azIcon("", t.to_id, t.to_name) || GENERIC)}<b>${esc(t.to_name)}</b><span>${esc(t.to_subscription_name)}</span></li>`).join("")}</ul>`; },
      lens: (o) => {
        const l = o.raw, q = l.interview_request;
        return lead(T("아직 확인된 취약점이 아닙니다. 발견된 CVE 수에 더하지 않습니다.", "Not a confirmed vulnerability. It is not added to the CVEs that were found.")) + part(T("지금 상태", "State now"), signals(l.live_hypothesis_count, T("점검을 아직 실행하지 않았습니다.", "The check has not run yet."))) + part(T("이 약점이 있으면", "What it makes possible"), rich(tx(LENS_HELP[l.id]?.[0]))) + part(T("고치는 방법", "How to fix it"), rich(tx(LENS_HELP[l.id]?.[1]))) + savedAnswer(l.interview) + answerForm("unknown-vuln", l.id, q?.choices || ["reviewed_false_positive", "mitigation_in_place", "needs_dynamic_proof"].map((code) => ({ code })), T("직접 확인한 결과", "What you found out"))
          + facts([[T("약점 번호", "Weakness numbers"), mono(l.cwes)], [T("지원 언어", "Languages"), mono(l.languages)], [T("확정 조건", "Confirmed when"), T(`서로 다른 AI 모델 ${l.quorum}개가 동의`, `${l.quorum} different AI models agree`)], [T("동작 방식", "Action"), T("알림만 보냄", "Alert only")]]);
      },
      tool: (o) => { const c = o.raw; return part(T("하는 일", "What it does"), esc(o.why)) + part(T("지금", "Now"), o.state) + facts([[T("버전", "Version"), c.version === "unselected" ? "" : esc(c.version)], [T("라이선스", "License"), esc(String(c.license || "").replace(/^LicenseRef-review-required$/, T("검토 필요", "Needs a review")).replace(/^LicenseRef-/, ""))], [T("도구 ID", "Tool ID"), esc(c.id)]]); },
      policy: (o) => {
        const x = o.raw, limit = Object.entries(DEADLINE).map(([tier, days]) => [DUE_KIND[tier], dueText(days)]);
        return part(T("내용", "Content"), esc(o.why)) + (x.id === "fdai.code-security.priority" ? `<h4>${T("조치 기한", "Deadline")}</h4><ul class="rx-res">${limit.map(([k, v]) => `<li><b>${tx(k)}</b><span>${v}</span></li>`).join("")}</ul>` : "") + facts([[T("항목 수", "Entries"), num(x.item_count)], [T("버전", "Version"), esc(x.version)], [T("파일", "File"), `<code>${esc(x.file)}</code>`], [T("정책 ID", "Policy ID"), esc(x.id)]]);
      },
      stage: (o) => { const x = o.raw; return part(T("확인 방법", "How it is checked"), esc(tx(STAGE[x.stage]?.[1]) || said(x.gate_ko))) + part(T("지금", "Now"), x.count === null ? T("아직 측정하지 않았습니다.", "Not measured yet.") : T(`${num(x.count)}개`, num(x.count))); },
      res: (o) => lead(o.group ? T(`리소스 그룹: ${esc(o.group)}`, `Resource group: ${esc(o.group)}`) : T("구독", "Subscription")) + (o.group ? subPart([{ id: o.id.slice(4) }]) : "") + `<h4>${T(`문제 ${num(o.items.length)}개`, many(o.items.length, "problem"))}</h4><div class="rx-probs">${o.items.map((i) => `<button type="button" data-goto="${esc(i.id)}"><i class="s-${i.sev}"></i><span>${esc(titleOf(i))}</span><em>${sevName(i.sev)}</em></button>`).join("")}</div>`,
      pk: (o) => {
        const line = (k) => `<li><b>${esc(k.name)}</b><span>${sevName(k.sev)}, ${T(`취약점 ${k.ids.length}개`, many(k.ids.length, "vulnerability", "vulnerabilities"))}</span></li>`, more = o.pk.slice(8);
        return lead((o.bare ? "" : `${counted("pkg", o.pk.length)}, `) + counted("cve", o.cves)) + part(T("조치 기한", "Deadline"), T(`발견 후 ${dueText(o.due)} 안에`, `Within ${dueText(o.due)} of detection`)) + part(T("조치 방법", "What to do"), o.bare ? esc(tx(o.text.todo)) : o.image ? T("최신 기본 이미지로 다시 빌드하세요.", "Rebuild on a current base image.") : T("보안 수정 버전으로 올리고 테스트하세요.", "Move to a version with the security fix and test it.")) + part(T("주의", "Be careful"), T("수정 버전이 아직 없는 패키지가 있을 수 있습니다.", "Some packages may have no fixed version yet."))
          + `${o.bare ? "" : `<h4>${T("패키지", "Packages")}</h4><ul class="rx-res">${o.pk.slice(0, 8).map(line).join("")}</ul>`}${more.length ? `<details><summary>${T(`${more.length}개 더 보기`, `Show ${more.length} more`)}</summary><ul class="rx-res">${more.map(line).join("")}</ul></details>` : ""}<details><summary>${T("CVE 번호", "CVE numbers")}</summary><p class="rx-cves">${o.pk.flatMap((k) => k.ids).map((c) => `<button type="button" class="rx-link" data-cve="${esc(c)}">${esc(c)}</button>`).join(" ")}</p></details><p class="rx-more-at"><a href="/operations/vulnerability-risk">${T("노출 위험에서 보기", "See exposure risk")}</a></p>`;
      },
      control: (o) => controlBody(o, o.raw),
    };
    /** Details that need another request. Each draws first what is known already. */
    const FETCH = {
      async cve(o, put) {
        put(cveBody(o.raw, o.using));
        if (o.using) return;
        o.using = await read(`${GOV}security/services?find=${encodeURIComponent(o.raw.cve_id)}`).catch(() => ({ failed: true }));
        put(cveBody(o.raw, o.using));
      },
      async rule(o, put) {
        const x = o.x, own = PROBLEM[x.id], fix = (d) => (own ? esc(tx(own[4])) : rich(first(said(d.recommended_config_ko, d.recommended_config_en))));
        const head = (d) => lead(d && !NAME[x.id] ? rich(first(said(d.description_ko || d.summary, d.description_en))) : "") + `<div class="rx-use"><span>${T("사용", "In use")}</span>${switchOf(x)}</div><h4>${T("확인 결과", "Result")}</h4><p data-outcome="${esc(x.id)}">${outcome(x)}</p>`;
        const hits = st.ix.hits[x.id] || [], hist = `<h4>${T("변경 기록", "Change log")}</h4><div data-history="${esc(x.id)}">${loading()}</div>`;
        put(head() + loading());
        const d = await ruleDetail(x.id);
        put(head(d) + (x.violated ? part(T("조치 방법", "What to do"), fix(d)) + part(T("주의", "Be careful"), own?.[5] ? esc(tx(own[5])) : "") : "") + (x.violated ? placeList(T("대상", "Resources"), hits, UNIT_IS_SUB.has(x.id) ? 0 : x.violated) : "") + hist + conditions(d)
          + facts([[T("효과", "Benefit"), rich(said(d.benefit_ko, d.benefit_en))], [T("확인 방법", "How to check"), rich(said(d.verify_ko, d.verify_en))], [T("동작 방식", "Action"), x.m === "see" ? T("알림만", "Alert only") : T("조치까지 제안", "Suggests a fix")], [T("FDAI의 변경", "Change by FDAI"), T(...changeAbility(x.m === "fix", x.proof))], [T("예외", "Exemption"), x.exempt ? T("리소스마다 등록할 수 있음", "Possible for a single resource") : ""], [T("공격 기법", "Attack techniques"), mono(d.mitre_techniques)], ...ruleFacts({ ...x, n: said(d.title_ko, d.title_en) || x.n }), [T("원문", "Original text"), outside(d.source_url, T("출처 열기", "Open the source"))]]));
        fillHistory(x.id);
      },
      async cat(o, put) {
        const x = o.x, found = x.f ? [...new Map(x.f.flatMap((id) => st.ix.hits[id] || []).map((h) => [h.id, h])).values()] : [];
        const n = x.f ? Math.max(found.length, ...x.f.map((id) => st.ix.findings.find((f) => f.id === id)?.count || 0)) : 0;
        const says = x.f ? T(`${esc(x.by)}가 확인해 ${num(n)}개에서 문제를 찾았습니다. 켜고 끄는 것은 Azure에서 합니다.`, `${esc(x.by)} found a problem in ${many(n, "resource")}. It is turned on and off in Azure.`) : x.dead ? T("지원이 끝난 규칙입니다. 사용하지 않습니다.", "This rule is retired and not in use.") : x.s === "proc" ? T("조직의 절차를 다루는 규칙입니다. 리소스를 자동으로 검사하지 않습니다.", "This rule is about how an organization works. It does not check resources.") : T("참고용 규칙입니다. FDAI에 검사 방법이 없어 켤 수 없습니다.", "A reference rule. FDAI has no check for it, so it cannot be turned on.");
        const html = (d) => lead(says) + (x.s === "proc" ? "" : part(T("대상 서비스", "Service"), tx(SERVICE[x.s]))) + part(T("점검 내용", "Topic"), tx(TOPIC[x.p])) + placeList(T(`대상 ${num(n)}개`, many(n, "resource")), found, n) + (x.v?.length ? `<h4>${T("포함된 기준", "Included versions")}</h4><p>${mono(x.v)}</p>` : "") + conditions(d) + facts([...ruleFacts(x), [T("원문", "Original text"), outside(d?.source_url, T("출처 열기", "Open the source"))]]);
        put(html());
        if (!x.f?.includes(x.id)) await ruleDetail(x.id).then((d) => put(html(d)), () => {});
      },
      async problem(o, put) {
        const { title, why, todo, care } = o.text, exempt = exemptionRule(o), again = o.rules.length > 0;
        const total = o.split ? o.split.reduce((n, [, v]) => n + v, 0) : UNIT_IS_SUB.has(o.id) ? 0 : o.n;
        const target = UNIT_IS_SUB.has(o.id) ? T("구독", "Subscriptions") : `${T("대상", "Resources")}: ${o.split ? o.split.map(([k, v]) => counted(KIND_UNIT[k] || "res", v)).join(", ") : amountOf(o)}`;
        const html = (ds) => lead(why || !ds ? esc(whyOf(o)) : rich(first(said(ds[0].current_state_ko, ds[0].current_state_en)))) + (todo ? part(T("조치 방법", "What to do"), esc(tx(todo))) : ds ? part(T("조치 방법", "What to do"), rich(first(said(ds[0].recommended_config_ko, ds[0].recommended_config_en)))) : o.outside ? part(T("조치 방법", "What to do"), T("아래 세부 정보의 원래 이름을 확인하세요.", "See the original name in the details below.")) : "") + part(T("주의", "Be careful"), care ? esc(tx(care)) : "")
          + placeList(target, o.hits, total) + (o.id === "sub-shield.ap-01" ? `<p class="rx-more-at"><button type="button" class="rx-btn" data-view="path">${T("공격 경로 보기", "Show the attack paths")}</button></p>` : "") + checksOf(o.rules, o.az)
          + (o.outside ? `<p class="rx-rest">${T("Azure가 찾은 문제입니다. 고치면 Azure가 다시 확인한 뒤 사라집니다.", "Found by Azure. After the fix it disappears once Azure has checked again.")}</p>` : st.form === "exempt" && exempt ? exemptionForm(o) : actions(again && ['data-job="verify"', T("다시 확인 요청", "Check again")], exempt && ['data-form="exempt"', T("예외 신청", "Request an exemption")]) + `<p class="rx-said" aria-live="polite">${again ? esc(recheckSays(o)) : ""}</p>`)
          + facts([[T("확인한 곳", "Checked by"), esc([...new Set([...(again ? ["FDAI"] : []), ...(o.az || []).map((f) => f.source)])].join(", "))], [T("원래 이름", "Original name"), [...o.rules.map((id) => byId(id)?.n), ...(o.az || []).map((f) => f.title)].filter(Boolean).map((t) => esc(plainName(t))).join("<br>")], [T("규칙 ID", "Rule ID"), [...o.rules, ...(o.az || []).map((f) => f.id)].map(esc).join("<br>")]]);
        put(html());
        if (recheckWaits(o)) followRecheck(o);
        // The resources are known already, so they stay when only the longer explanation cannot be read.
        if (!title && again) await Promise.all(o.rules.map(ruleDetail)).then((ds) => put(html(ds)), () => {});
      },
      async adv(o, put) {
        const i = o.adv, bucket = st.f.done || "active"; let several = false;
        const base = (d) => (d ? part(T("이유", "Why"), esc(said(d.description_ko, d.description_en))) + part(T("할 일", "What to do"), esc(said(d.remediation_ko, d.remediation_en)) || T("아래 원문의 안내를 따르세요.", "Follow the original text below.")) : loading())
          + (i.retirement_date ? part(T("지원 종료", "End of support"), `${esc(endsText(i))}. ${T("아직 쓰는지는 확인하지 못했습니다", "Whether it is still used is unknown")}`) : "") + part(T("효과", "Effect"), i.potential_score_increase_pct ? T(`${tx(PILLAR[i.pillar])} 점수가 최대 ${Math.round(i.potential_score_increase_pct)}점 오릅니다`, `Raises the ${tx(PILLAR[i.pillar]).toLowerCase()} score by up to ${Math.round(i.potential_score_increase_pct)}`) : "") + part(T("서비스 영향", "Effect on the service"), tx(DOWNTIME[i.downtime_class]))
          + part(T("비용", "Cost"), i.total_yearly_savings_usd ? T(`1년에 $${num(i.total_yearly_savings_usd)} 절감`, `Saves $${num(i.total_yearly_savings_usd)} a year`) : i.pillar === "cost" ? T("절감 금액은 아직 계산하지 않았습니다", "The savings have not been calculated yet") : tx(COST[i.cost_implication_tier]));
        put(base());
        const d = (await read(`${ADV}recommendations/${encodeURIComponent(i.id)}`)).rule || {}, list = (d.instances || []).filter((x) => x.effective_bucket === bucket);
        several = subsOf(list).length > 1;
        const pickRow = (x) => `<li><label><input type="checkbox" name="res" value="${esc(x.resource_id)}" checked>${pic(azIcon(x.resource_type || i.resource_types?.[0], x.resource_id, x.resource_name) || GENERIC)}<b>${esc(x.resource_name)}</b></label><span>${[x.resource_group === "subscription-root" ? "" : x.resource_group, several ? subOf(x.resource_id) : ""].filter(Boolean).map(esc).join(" · ")}${x.disposition_reason ? `<br>${esc(x.disposition_reason)}` : ""}</span></li>`;
        const rest = list.slice(6), count = i[`${bucket}_count`];
        const targetsHtml = list.length ? `${subPart(list)}<h4>${tx(BUCKET[bucket])} ${counted("res", count)}</h4><p class="rx-rest"><span data-picked></span> <button type="button" class="rx-link" data-job="pick-all">${T("모두 선택", "Select all")}</button> <button type="button" class="rx-link" data-job="pick-none">${T("모두 해제", "Clear all")}</button></p><ul class="rx-res rx-picks">${list.slice(0, 6).map(pickRow).join("")}</ul>${rest.length ? `<details><summary>${T(`${num(rest.length)}개 더 보기`, `Show ${num(rest.length)} more`)}</summary>${list.length > 15 ? `<input class="rx-nf" type="search" placeholder="${T("이름 찾기", "Find a name")}" aria-label="${T("대상 이름 찾기", "Find a resource by name")}">` : ""}<ul class="rx-res rx-picks">${rest.map(pickRow).join("")}</ul></details>` : ""}${count > list.length ? `<p class="rx-rest">${T(`한 번에 ${num(list.length)}개까지 표시합니다.`, `At most ${num(list.length)} are shown at once.`)}</p>` : ""}` : "";
        const why = st.form === "postpone" ? T("미루는 이유", "Why later") : T("제외하는 이유", "Why leave it out");
        const act = !list.length ? "" : bucket !== "active" ? actions(['data-advise="reopen"', T("다시 처리 전으로", "Back to open")]) : ["postpone", "dismiss"].includes(st.form) ? `<form data-send="${st.form}">${note(why, true)}${sendRow(st.form === "postpone" ? T("14일 미루기", "Postpone 14 days") : T("제외하기", "Leave out"), true)}</form>`
          : actions(['data-advise="complete"', T("완료로 표시", "Mark as done")], ['data-form="postpone"', T("14일 뒤에", "In 14 days")], ['data-form="dismiss"', T("제외", "Leave out")], ['data-job="plan"', T("조치 계획 보기", "Show the plan")]);
        put(`${base(d)}<div data-plan></div>${targetsHtml}${act}<p class="rx-said" aria-live="polite"></p><div class="rx-ask"><span>${T("도움이 됐나요?", "Was this helpful?")}</span><button type="button" class="rx-btn" data-helpful="1">${T("예", "Yes")}</button><button type="button" class="rx-btn" data-helpful="0">${T("아니요", "No")}</button></div>`
          + facts([[T("참고", "Note"), esc(said(d.reliability_tradeoff_ko, d.reliability_tradeoff_en))], [T("이점", "Benefit"), esc(said(d.benefits_ko, d.benefits_en))], [T("분야", "Area"), tx(PILLAR[i.pillar])], [T("충족률", "Completion"), `${i.completion_pct}%`], [T("확인한 리소스", "Checked resources"), num(i.total_evaluated)], [T("담당 에이전트", "Agent"), esc(i.owner_agent)], [T("비용 근거", "Cost basis"), (d.cost_factors || []).map((x) => esc(said(x))).filter(Boolean).join("<br>")], [T("근거", "Based on"), esc(i.waf_ref)], [T("원문", "Original text"), outside(d.learn_more_url, "Microsoft Learn")], [T("규칙 ID", "Rule ID"), esc(i.id)]]));
        countPicked();
      },
      async ask(o, put) {
        if (o.use) {
          const i = o.use;
          return put(lead(esc(endsText(i))) + `<form data-send="use"><fieldset class="rx-set"><legend>${T("사용 여부", "Is it in use?")}</legend><label class="rx-choice"><input type="radio" name="choice" value="no" required><span>${T("쓰지 않음", "Not used")}</span></label><label class="rx-choice"><input type="radio" name="choice" value="yes"><span>${T("쓰고 있음", "Used")}</span></label></fieldset>${part(T("쓰고 있다면", "If it is used"), esc(tx(RETIRE[i.id]?.[1]) || said(i.title_ko, i.title_en)))}${sendRow(T("답변 저장", "Save the answer"))}</form>` + facts([[T("대상", "Resources"), esc(targets(i, i.active_count))], [T("규칙 ID", "Rule ID"), esc(i.id)]]));
        }
        const a = o.ask;
        put(loading());
        if (!o.raw) {
          if (a.domain_kind === "framework") o.raw = (await read(`${GOV}frameworks?framework=${encodeURIComponent(a.framework)}&limit=120&q=${encodeURIComponent(a.control_id)}`)).controls.find((c) => c.control_id === a.control_id);
          else if (a.domain_kind === "vulnerability") o.raw = (await read(`${GOV}security/cves?limit=5&q=${encodeURIComponent(a.control_id)}`)).cves.find((c) => c.cve_id === a.control_id);
          else o.raw = (st.lens ||= await read(`${GOV}security/unknown-vulns`)).lenses.find((l) => l.id === a.control_id);
        }
        if (!o.raw) throw new ApiError(404, "not_found");
        put(a.domain_kind === "framework" ? controlBody({ fw: a.framework }, o.raw) : a.domain_kind === "vulnerability" ? cveBody(o.raw, { failed: true }) : BODY.lens({ raw: o.raw }));
      },
    };
    // These two count subscriptions, not resources.
    const UNIT_IS_SUB = new Set(["sub-shield.ap-01", "sub-shield.ap-03"]);
    const kindOf = (o) => (o.res ? "res" : o.pk ? "pk" : o.pane || o.kind || (o.ask || o.use ? "ask" : "problem"));
    const KIND_NAME = { fix: ["취약점 조치", "Vulnerability fix"], service: ["서비스", "Service"], unsure: ["확인 필요", "To check"], unkept: ["참고", "For information"], gap: ["확인 필요", "To check"], watch: ["필수 관제", "Monitoring"], cause: ["설정 필요", "Needs setup"], event: ["Azure 공지", "Azure notice"], adv: ["제안", "Suggestion"], path: ["공격 경로", "Attack path"], link: ["구독 사이 연결", "Subscription link"], lens: ["사전 점검", "Early check"], tool: ["분석 도구", "Analysis tool"], policy: ["처리 기준", "Handling rule"], stage: ["확인 단계", "Step"], exempt: ["예외", "Exemption"], cve: ["취약점", "Vulnerability"], cat: ["탐지 규칙", "Detection rule"], rule: ["탐지 규칙", "Detection rule"], ask: ["답변 필요", "Needs an answer"] };
    const headline = (o) => { const kind = kindOf(o); return kind === "res" ? o.name : kind === "problem" || kind === "pk" ? titleOf(o) : kind === "ask" ? askRow(o).title : kind === "cve" || kind === "control" || kind === "exempt" ? refWords(o).title : kind === "rule" || kind === "cat" ? ruleName(o.x) : o.title; };
    /** The id behind a row, without the marks that the screen adds. */
    const plainId = (o) => String(o.x?.id || o.adv?.id || o.use?.id || o.ask?.control_id || o.raw?.control_id || o.raw?.cve_id || (o.pane === "path" ? o.raw.id : o.id)).replace(/^(res|ev|cause|link|stage|pkg|lens|tool|sv):/, "");
    /** The same helpers at the end of every detail, and the related screens for a rule or a resource. */
    const tail = (o) => {
      const kind = kindOf(o), rule = ["rule", "cat", "problem"].includes(kind), id = o.res ? o.id.slice(4) : "", item = id ? `?item=${encodeURIComponent(id)}` : "";
      return `<div class="rx-tail"><button type="button" data-job="chat">${T("채팅으로 질문", "Ask in chat")}</button><button type="button" data-job="link">${T("링크 복사", "Copy link")}</button><button type="button" data-job="id">${T("ID 복사", "Copy ID")}</button>${rule ? `<button type="button" data-job="check">${T("점검 목록에 추가", "Add to checklist")}</button>` : ""}${rule || id ? `<a href="/governance/ontology${item}">${T("관계 보기", "Relations")}</a><a href="/governance/blast-radius${item}">${T("변경 영향", "Change impact")}</a>` : ""}</div>`;
    };
    /** What the panel depends on, also whether the rules it names have arrived. The same mark means that the open panel can stay as it is. */
    const markOf = (o) => [o.id, isEn(), o.k, o.state, st.form, o.n, st.tab === "adv" ? st.f.done || "" : "", Boolean(st.ix), o.run, o.at, Boolean(st.alerts), Boolean(st.liveDone), Boolean(st.setup), st.stamp || 0].join("|");
    function panel(o) {
      const el = root.querySelector(".rx-panel");
      if (!el || !o) return;
      const kind = kindOf(o), sev = ["problem", "pk", "path", "rule", "cat", "cve", "fix"].includes(kind) ? o.sev || o.x?.sev || o.raw?.severity : null;
      const watch = kind === "watch" && watchBadge(o);
      const badge = watch ? esc(watch[0]) : sev && !(o.x && o.x.base !== "bad") ? sevName(sev) : kind === "control" ? tx(RESULT[o.state]) : kind === "res" ? sevName(o.sev) : tx(KIND_NAME[kind]) || "";
      const color = watch ? watch[1] : sev && !(o.x && o.x.base !== "bad") ? sev : kind === "res" ? o.sev : "medium";
      const head = `<div class="rx-ph"><span class="rx-badge s-${color}">${badge}</span><button type="button" class="rx-x" data-close aria-label="${T("상세 닫기", "Close details")}">${ic("x")}</button></div><h3>${esc(headline(o))}</h3>`;
      const mark = (el.dataset.mark = markOf(o));
      const put = (html) => {
        const now = root.querySelector(".rx-panel");
        if (now?.dataset.mark !== mark) return;
        const open = new Set([...now.querySelectorAll("details[data-keep][open]")].map((d) => d.dataset.keep)), at = now.scrollTop;
        now.replaceChildren(...nodesOf(head + html + tail(o)));
        now.querySelectorAll("details[data-keep]").forEach((d) => { if (open.has(d.dataset.keep)) d.open = true; });
        now.scrollTop = at;
        fit();
      };
      if (BODY[kind]) return put(BODY[kind](o));
      FETCH[kind](o, put).catch((e) => { window.__fdaiReportDiag?.("governance", e); put(unread()); });
    }
