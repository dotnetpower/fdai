    // The first tab: what was found, by problem, by resource, or as attack paths.
    const VIEWS = [["issue", ["문제별", "By problem"]], ["res", ["리소스별", "By resource"]], ["path", ["공격 경로", "Attack paths"]]];
    const viewSwitch = () => segment(T("보기", "View"), "data-view", VIEWS.map(([k, t]) => [k, tx(t)]), st.view);
    const wordsOf = (o) => [titleOf(o), whyOf(o), amountOf(o), o.raw, ...o.rules, ...o.hits.flatMap((h) => [h.name, h.group]), ...(o.az || []).map((f) => f.title), ...(o.pk || []).flatMap((p) => [p.name, ...p.ids])].filter(Boolean).join(" ").toLowerCase();
    const todoFoot = () => {
      const off = st.items.filter(muted).length;
      return `<p class="rx-foot" data-foot>${off ? `${T(`규칙을 꺼서 보이지 않는 항목 ${off}개.`, `${many(off, "item is", "items are")} hidden because the rule is off.`)} <button type="button" data-offs>${T("꺼진 규칙 보기", "Show the rules that are off")}</button><br>` : ""}<button type="button" data-ref="exempt" data-from="todo">${T("예외", "Exemptions")}</button><button type="button" data-tab="rules">${T("탐지 규칙 전체", "All detection rules")}</button></p>`;
    };
    function todoTab() {
      const title = T("조치할 항목", "To fix");
      if (st.view === "path") return pathView();
      if (st.err.index) return hero(title) + failed();
      if (!st.items) return waiting(title);
      const all = st.items.filter((o) => !muted(o)), count = (s) => all.filter((o) => o.sev === s).length, urgent = count("critical"), q = st.q.trim().toLowerCase();
      const hit = all.filter((o) => (st.theme === "all" || o.theme === st.theme) && (!st.sev || o.sev === st.sev) && (!q || wordsOf(o).includes(q)));
      const narrowed = st.theme !== "all" || st.sev || q, shown = narrowed || st.low ? hit : hit.filter((o) => rank[o.sev] < 2), rest = hit.length - shown.length;
      const line = (o) => row({ id: o.id, sev: o.sev, icon: o.icon, title: titleOf(o), why: whyOf(o), state: amountOf(o) }, o.theme);
      const list = st.view === "res" ? resourceView(hit, q) : SEV.map(([k, name]) => {
        const group = shown.filter((o) => o.sev === k), most = st.all[k] || (narrowed ? PAGE : 8), cut = group.length <= most + 2 ? group : group.slice(0, most), more = group.length - cut.length;
        return group.length ? `<h3 class="rx-group s-${k}">${tx(name)}</h3>${cut.map(line).join("")}${more ? `<button type="button" class="rx-more is-in" data-more="${k}">${T(`${tx(name)} ${more}개 더 보기`, `Show ${more} more`)}</button>` : ""}` : "";
      }).join("");
      const text = [urgent && T(`긴급 ${urgent}개를 먼저 확인하세요.`, `Start with the ${urgent} critical ones.`), st.ix.at && T(`마지막 확인: ${ago(st.ix.at)}`, `Last check: ${ago(st.ix.at)}`)].filter(Boolean).join(" ");
      return hero(all.length ? T(`조치할 항목 ${num(all.length)}개`, `${many(all.length, "item")} to fix`) : T("조치할 항목 없음", "Nothing to fix"), text, `<button type="button" class="rx-btn" data-job="refresh">${T("새로 고침", "Refresh")}</button>`)
        + `<div class="rx-sev${st.sev ? " has-pick" : ""}" role="group" aria-label="${T("심각도로 보기", "By severity")}">${SEV.filter(([k]) => count(k)).map(([k, name]) => `<button type="button" class="s-${k}" data-sev="${k}" aria-pressed="${st.sev === k}" style="flex:${count(k)} 1 0"><i></i>${tx(name)}<b>${count(k)}</b></button>`).join("")}</div>
        <div class="rx-tools">${THEMES.map(([k, t]) => `<button type="button" class="rx-chip" data-theme-pick="${k}" aria-pressed="${st.theme === k}">${tx(t)}</button>`).join("")}${viewSwitch()}${search(T("이름, 리소스, CVE 검색", "Search name, resource, CVE"), T("조치할 항목 검색", "Search the items"), st.q)}</div>`
        + split(`<div class="rx-list">${list || (all.length ? nothing() : `<div class="rx-empty">${T("지금 고칠 문제가 없습니다.", "There is no problem to fix right now.")}</div>`)}${rest && st.view !== "res" ? `<button type="button" class="rx-more" data-low>${T("보통, 낮음 항목 보기", "Show medium and low items")}</button>` : ""}</div>${subscription() === "all" ? "" : `<p class="rx-foot">${T("취약한 패키지는 모든 구독의 결과입니다.", "Vulnerable packages cover every subscription.")}</p>`}${todoFoot()}`);
    }
    function resourceView(items, q) {
      const groups = {};
      for (const x of byResource(items).values()) {
        x.items.sort((a, b) => rank[a.sev] - rank[b.sev]);
        x.sev = x.items[0].sev;
        (groups[x.group] ||= []).push(x);
      }
      const list = Object.entries(groups).map(([name, l]) => {
        const named = q && !name.toLowerCase().includes(q) ? l.filter((x) => x.name.toLowerCase().includes(q)) : [];
        const shown = (named.length ? named : l).sort((a, b) => rank[a.sev] - rank[b.sev] || b.items.length - a.items.length);
        return { name, l: shown, sev: shown[0].sev, n: new Set(shown.flatMap((x) => x.items.map((o) => o.id))).size };
      }).sort((a, b) => rank[a.sev] - rank[b.sev] || b.n - a.n);
      st.res = new Map(list.flatMap((g) => g.l).map((x) => [x.id, x]));
      const cap = st.all.groups || PAGE, rest = list.length - cap;
      return list.slice(0, cap).map((g) => {
        const open = st.all[`g:${g.name}`] ?? (list.length < 3 || g.l.some((x) => x.id === st.open));
        return `<button type="button" class="rx-row is-group" data-group="${esc(g.name)}" aria-expanded="${open}"><span class="rx-ic">${pic(g.name ? RG_ICON : SUB_ICON)}</span><span><span class="rx-t">${esc(g.name || T("구독", "Subscriptions"))}</span><span class="rx-s">${T(`리소스 ${num(g.l.length)}개, 문제 ${num(g.n)}종류`, `${many(g.l.length, "resource")}, ${many(g.n, "kind")} of problem`)}</span></span><span class="rx-badge s-${g.sev}">${sevName(g.sev)}</span>${ic("go")}</button>${open ? g.l.map((x) => `<button type="button" class="rx-row is-child" data-open="${esc(x.id)}" aria-expanded="${st.open === x.id}"><span class="rx-ic">${pic(x.icon)}</span><span><span class="rx-t">${esc(x.name)}</span></span><span class="rx-n">${T(`문제 ${num(x.items.length)}개`, many(x.items.length, "problem"))}</span>${ic("go")}</button>`).join("") : ""}`;
      }).join("") + (rest > 0 ? `<button type="button" class="rx-more is-in" data-more="groups">${T(`리소스 그룹 ${num(rest)}개 더 보기`, `Show ${num(rest)} more resource groups`)}</button>` : "");
    }

    // ---- attack paths of the subscription guard: entry point, steps, asset, and the place that cuts most paths ----
    const PEOPLE = "/azure-icons/users.svg";
    const stepIcon = (name, x) => {
      const id = x.ids.find((i) => i.endsWith(`/${name.toLowerCase()}`));
      if (id && azIcon("", id, name)) return azIcon("", id, name);
      if (name === x.steps.at(-1) && azIcon(x.kind, "", name)) return azIcon(x.kind, "", name);
      if (/ (User|Contributor|Reader|Owner|Officer|Operator)$/.test(name)) return PEOPLE;
      if (/^(id|umi|mi)-|-id-/.test(name)) return azIcon("microsoft.managedidentity/userassignedidentities") || PEOPLE;
      if (/^func-/.test(name)) return azIcon("microsoft.web/sites", "", name) || GENERIC;
      return /(^|-)ca-/.test(name) ? "/azure-icons/container-apps.svg" : GENERIC;
    };
    function attackPaths(s) {
      const cuts = Object.fromEntries((s.choke_points || []).map((c) => [c.choke_point.resource_name, c.choke_point]));
      const names = Object.fromEntries(s.subscriptions.map((x) => [x.subscription_id, x.subscription_name]));
      return s.alerts.filter((a) => /^ap:AP-01:/.test(a.alert.dedup_key || "") && (!st.ix?.scope || a.subscription_id === st.ix.scope)).map((a) => {
        const b = a.alert, body = b.body_ko || "", steps = (body.match(/공격 경로: ([^|]+?) \|/)?.[1] || "").split(" -> "), road = steps.length > 1;
        const cut = body.match(/자동변경 없음\): `[^`]+` \(`([^`]+)`\)/)?.[1] || steps[0];
        const raw = { id: b.attack_path_ids?.[0] || b.alert_id, steps, cut, act: b.proposed_action_types?.[0], n: cuts[cut]?.paths_severed || 1, sub: names[a.subscription_id], kind: body.match(/`\(([a-z-]+)\)/)?.[1], mitre: [...new Set(body.match(/T\d{4}(\.\d+)?/g) || [])], ids: (b.top_choke_points || []).map(String) };
        return { id: `path:${b.alert_id}`, pane: "path", sev: b.severity, title: road ? `${steps[0]} → ${steps.at(-1)}` : steps[0], why: road ? T(`막을 곳: ${cut}`, `Block at: ${cut}`) : T("모든 네트워크에서 접속할 수 있습니다", "It accepts connections from every network"), state: sevName(b.severity), icon: stepIcon(steps[0], raw), raw };
      }).filter((p) => p.title).sort((a, b) => rank[a.sev] - rank[b.sev] || b.raw.n - a.raw.n);
    }
    function subscriptionLinks(s) {
      const from = new Map();
      for (const l of s.cross_subscription_links || []) {
        if (!l.high_risk || (st.ix?.scope && ![l.from_subscription, l.to_subscription].includes(st.ix.scope))) continue;
        const k = `${l.from_name}|${l.from_subscription}`;
        from.set(k, (from.get(k) || []).concat(l));
      }
      return [...from].map(([k, all]) => {
        const first = all[0], to = [...new Map(all.map((t) => [t.to_id, t])).values()];
        return { id: `link:${k}`, pane: "link", raw: first, to, title: first.from_name, why: T(`${first.from_subscription_name}에서 ${first.to_subscription_name}(으)로`, `From ${first.from_subscription_name} to ${first.to_subscription_name}`), icon: azIcon("", first.from_id, first.from_name) || (/role-assignment/.test(first.from_type) ? PEOPLE : GENERIC), state: T(`${num(to.length)}곳`, many(to.length, "place")) };
      }).sort((a, b) => b.to.length - a.to.length);
    }
    function pathView() {
      const title = T("공격 경로", "Attack paths"), views = `<div class="rx-tools is-views">${viewSwitch()}</div>`;
      if (st.err.path) return hero(title) + views + failed();
      if (!st.shield) return hero(title) + views + skel;
      const s = st.shield, paths = attackPaths(s), links = subscriptionLinks(s), roads = paths.filter((p) => p.raw.steps.length > 1), open = paths.filter((p) => p.raw.steps.length < 2);
      const subs = s.subscriptions.filter((x) => !st.ix?.scope || x.subscription_id === st.ix.scope), stale = (s.stale_subscription_count || 0) + (s.missing_subscription_count || 0);
      st.pane = paths.concat(links);
      const lines = (l, empty) => `<div class="rx-list">${l.map((o) => row(o, "door")).join("") || `<div class="rx-empty">${empty}</div>`}</div>`;
      return hero(roads.length ? T(`공격 경로 ${num(roads.length)}개`, many(roads.length, "attack path")) : T("공격 경로 없음", "No attack path"), `${T("인터넷에서 핵심 자산까지 이어지는 길입니다. 한 곳만 막아도 끊깁니다.", "Ways from the internet to critical assets. Blocking one place cuts the way.")} ${T("마지막 확인", "Last check")}: ${ago(s.observed_at_ms)}`) + views
        + split(`${lines(roads, T("찾은 공격 경로가 없습니다.", "No attack path was found."))}${open.length ? `<h3 class="rx-h">${T("인터넷에 열린 핵심 자산", "Critical assets open to the internet")}</h3>${lines(open)}` : ""}
        <h3 class="rx-h">${T("구독 사이 연결", "Links between subscriptions")}</h3>${lines(links, T("위험한 연결이 없습니다.", "No risky link was found."))}
        <h3 class="rx-h">${T("확인한 구독", "Checked subscriptions")}</h3><ul class="rx-res is-box">${subs.map((x) => `<li>${pic(SUB_ICON)}<b>${esc(x.subscription_name)}</b><span>${T(`리소스 ${num(x.evaluated_resources)}개, 방어 점수 ${x.defense_score_100}점`, `${many(x.evaluated_resources, "resource")}, defense score ${x.defense_score_100}`)}</span></li>`).join("")}</ul>${stale || s.unread_role_count ? `<p class="rx-foot">${T(`자료가 오래됐거나 없는 구독 ${num(stale)}개, 읽지 못한 권한 ${num(s.unread_role_count)}개는 계산에서 빠졌습니다.`, `Left out: ${many(stale, "subscription")} with old or no data and ${many(s.unread_role_count, "permission")} that could not be read.`)}</p>` : ""}`);
    }
