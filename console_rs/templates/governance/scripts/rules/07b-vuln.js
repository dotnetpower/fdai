// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The vulnerabilities that were found, as a map: one block for each place, one tile for each thing to change.
    // A tile is as large as the number of vulnerabilities it has. Public CVEs that nobody found here are another view.
    const cveN = (n) => T(`취약점 ${num(n)}개`, many(n, "vulnerability", "vulnerabilities"));
    /** What Defender for Cloud checks: [type, name of one, many, title of the change, how]. The last entry fits every other kind. */
    const AZ_KIND = [
      [/container-?registr/i, ["컨테이너 레지스트리", "container registry", "container registries"], ["레지스트리에 있는 이미지를 새로 만들어 올리기", "Rebuild and push the images in the registries"], ["Defender for Cloud 권장 사항에서 이미지 이름을 확인하고, 새로 빌드해 올린 뒤 이전 이미지를 지우세요.", "Look up the image names in the Defender for Cloud recommendations, push a new build, and delete the old image."]],
      [/kubernetes|managed-?cluster|\baks\b/i, ["쿠버네티스 클러스터", "Kubernetes cluster"], ["실행 중인 이미지를 새 버전으로 바꾸기", "Replace the running images with newer ones"], ["Defender for Cloud 권장 사항에서 이미지 이름을 확인하고, 새 버전으로 빌드해 다시 배포하세요.", "Look up the image names in the Defender for Cloud recommendations, then build and deploy newer versions."]],
      [/virtual-?machine|compute|hybrid|server$/i, ["가상 머신", "virtual machine"], ["운영 체제와 프로그램 업데이트하기", "Update the operating system and the programs"], ["Defender for Cloud 권장 사항에서 프로그램 이름을 확인하고 업데이트를 설치하세요. 설치한 뒤 다시 시작해야 할 수 있습니다.", "Look up the programs in the Defender for Cloud recommendations and install the updates. A restart may be needed."]],
      [/./, ["Azure 리소스", "Azure resource"], ["Defender for Cloud 권장 사항 처리하기", "Follow the Defender for Cloud recommendations"], ["Defender for Cloud 권장 사항에서 리소스마다 필요한 조치를 확인하세요.", "Look up what each resource needs in the Defender for Cloud recommendations."]],
    ];
    const azKind = (p) => AZ_KIND.find(([re]) => re.test(p.resource_type || "-"));
    const placeName = (p) => {
      if (p.kind !== "azure") return p.name.split("/").slice(-3).join("/");
      const [, [ko, one, more]] = azKind(p);
      return T(`${ko} ${num(p.resource_count)}개`, many(p.resource_count, one, more));
    };
    const placeKind = (p) => (p.kind === "machine" ? svKind(p.runs[0] || { type: "" }) : p.kind === "image" ? T("컨테이너 이미지", "Container image") : T("코드 저장소", "Code repository"));
    const placeIcon = (p) => (p.kind === "machine" ? pic(azIcon(p.runs[0]?.type, p.runs[0]?.id) || GENERIC) : p.kind === "azure" ? pic(azIcon(p.resource_type, p.resources[0]?.id) || GENERIC) : ic(p.kind === "image" ? "pkg" : "log"));
    const fixTitle = (p, f) => (f.kind === "azure" ? tx(azKind(p)[2])
      : f.fix_state === "none_published" ? (f.kind === "base" && p.kind === "machine" ? T("운영체제 패키지, 수정 버전 없음", "Packages of the operating system, no fix yet") : f.kind === "base" ? T("베이스 이미지의 패키지, 수정 버전 없음", "Packages of the base image, no fix yet") : T(`${f.name}, 수정 버전 없음`, `${f.name}, no fix yet`))
      : f.kind === "base" && p.kind === "machine" ? T("운영체제 패키지 업데이트하기", "Update the packages of the operating system")
      : f.kind === "base" ? T("베이스 이미지를 새 버전으로 바꾸기", "Move to a newer base image")
        : f.kind === "file" ? T(`${f.name}의 패키지 올리기`, `Update the packages in ${f.name}`) : T(`${f.name} 올리기`, `Update ${f.name}`));
    const sevRank = (c) => rank[c.sev] ?? 9;
    const worstOf = (l) => [...l].sort((a, b) => sevRank(a) - sevRank(b))[0]?.sev || "low";
    const sevCount = (l) => SEV.map(([k]) => [k, l.filter((c) => c.sev === k).length]).filter(([, n]) => n);
    const sevLine = (l) => sevCount(l).map(([k, n]) => `${sevName(k)} ${num(n)}`).join(", ");
    const sevBar = (l) => `<span class="vx-bar" title="${esc(sevLine(l))}">${sevCount(l).map(([k, n]) => `<b class="is-${SEV_TONE[k]}" style="flex:${n}"></b>`).join("")}</span>`;
    const fixDue = (o) => Math.min(...o.list.map((c) => dueDays({ priority_tier: c.tier, due_days: c.due })));
    /** Why this change comes before the others, the strongest reason first. */
    const fixWhy = (o) => {
      const kev = o.list.filter((c) => c.kev).length, used = o.list.filter((c) => c.used).length, now = o.list.filter((c) => c.sev === "critical").length;
      return [kev && T(`실제 공격에 쓰인 취약점 ${num(kev)}개`, `${num(kev)} used in real attacks`), openText(o.at), used && T(`실행할 때 쓰는 패키지의 취약점 ${num(used)}개`, `${num(used)} in packages used at run time`), now && T(`긴급 ${num(now)}개`, `${num(now)} critical`)].filter(Boolean);
    };
    const openOf = (p) => (p.kind === "azure" ? p.open_count : p.runs.filter((r) => r.internet).length);
    /** What runs an image, in a few words. "Nobody could look" never reads as "nothing runs it". */
    const dark = () => st.vx?.running_images?.unread_clusters || [];
    /** The resources that keep an image running. The others run it only while they start. */
    const nowOn = (p) => p.runs.filter((r) => !r.start_only);
    const runText = (p) => (p.kind !== "image" ? ""
      : nowOn(p).length ? T(`${nameList(nowOn(p).map((r) => r.name), 1)}에서 실행 중`, `Runs in ${nameList(nowOn(p).map((r) => r.name), 1)}`)
        : p.runs.length ? T(`시작할 때만 실행 (${nameList(p.runs.map((r) => r.name), 1)})`, `Runs only at the start (${nameList(p.runs.map((r) => r.name), 1)})`)
        : !p.running_known || dark().length ? T("실행 여부 모름", "Not known if it runs") : T("실행하는 리소스 없음", "Nothing runs it"));
    const isLive = (p) => ["azure", "machine"].includes(p.kind) || nowOn(p).length > 0;
    /** What a change can remove: all, a part, nothing yet, or not known. */
    const FIX_STATE = { fixed: ["있음", "Yes"], partly: ["일부만 있음", "For some"], none_published: ["아직 없음", "None yet"] };
    const solves = (o) => { const n = num(o.list.length); return { fixed: T(`${n}개 해결`, `removes ${n}`), partly: T(`${n}개 중 일부 해결`, `removes some of ${n}`), none_published: T(`${n}개, 수정 버전이 아직 없음`, `${n}, no fixed version yet`) }[o.fix_state] || T(`관련 취약점 ${n}개`, cveN(o.list.length)); };
    /** Of several resources often only some are open, so their number is said. */
    const openText = (p) => (!p.internet ? "" : (p.kind === "azure" ? p.resource_count : nowOn(p).length) > 1 ? T(`인터넷에 열린 리소스 ${num(openOf(p))}개`, `${num(openOf(p))} open to the internet`) : T("인터넷에 열림", "Open to the internet"));
    const checkedAt = (p) => (p.observed_at ? T(`${ago(Date.parse(p.observed_at))} 검사`, `Checked ${ago(Date.parse(p.observed_at))}`) : T("검사 시각 기록 없음", "Time of the check not recorded"));

    const MAX_TILES = 40;
    const FIRST_PLACES = 8;
    /** The answer of the server in the words of the reader. `tiles` are what the map of a place shows. */
    function placesOf(d) {
      const known = (ids, used) => ids.map((id) => { const c = d.cves[id] || {}; return { id, sev: c.severity || "low", cvss: c.cvss, tier: c.tier, due: c.due_days, src: c.severity_source, kev: c.exploited, used: used.has(id) }; }).sort((a, b) => b.kev - a.kev || b.used - a.used || sevRank(a) - sevRank(b) || (b.cvss || 0) - (a.cvss || 0) || a.id.localeCompare(b.id));
      return d.places.map((p) => {
        const at = { ...p, key: p.id, gap: p.kind === "image" ? (d.unchecked_images || []).find((x) => x.image === p.name) : undefined, runs: [...(p.running_on || [])].sort((a, b) => b.internet - a.internet || Boolean(a.start_only) - Boolean(b.start_only) || a.name.localeCompare(b.name)).map((r) => ({ ...r, group: groupOf(r) })), resources: [...p.resources].sort((a, b) => b.internet - a.internet) };
        at.fixes = p.fixes.map((f) => ({ ...f, name: svName(f.name) })).map((f) => { const list = known(f.cves, new Set(f.used)); return { ...f, pane: "fix", at, list, title: fixTitle(p, f), sev: worstOf(list) }; });
        at.tiles = at.fixes.flatMap((o) => {
          const piece = (name, list, more) => ({ ...o, id: `${o.id}|${name}`, piece: { name, list, ...more } });
          if (o.kind === "base") return o.packages.map((k) => piece(k.name, o.list.filter((c) => k.cves.includes(c.id)), { version: k.version }));
          if (o.kind !== "azure") return [{ ...o, piece: { name: o.kind === "file" ? o.name.split("/").slice(-2).join("/") : o.name, list: o.list, whole: true } }];
          if (o.list.length <= 12) return o.list.map((c) => piece(c.id, [c]));
          return p.resources.map((r) => piece(r.name, o.list.filter((c) => r.cves.includes(c.id)), { resource: r }));
        }).sort((a, b) => tileN(b) - tileN(a));
        at.all = [...new Map(at.fixes.flatMap((o) => o.list).map((c) => [c.id, c])).values()];
        return at;
      });
    }
    const tileN = (o) => o.piece.list.length;
    let placesRun = 0;
    /** Reads the places. Results on the screen stay until the new ones are there. */
    async function loadPlaces(fresh) {
      const run = ++placesRun;
      try {
        const d = await read(`${GOV}security/places${fresh ? "?fresh=1" : ""}`);
        if (run !== placesRun) return;
        Object.assign(DEADLINE, d.deadline_days);
        st.vx = { ...d, at: placesOf(d) };
        delete st.err.vx;
      } catch (e) { if (run === placesRun) st.err.vx = e; }
      if (run === placesRun) { st.vxRun = false; redraw("vuln"); }
    }
    const needPlaces = () => { if (st.vx || st.err.vx || st.vxRun) return; st.vxRun = true; loadPlaces(); };

    /** Which view of the tab is open: "" is the map. */
    const vulnView = () => st.vv || (st.ref?.all ? "all" : "");
    const vulnViews = () => `<div class="rx-tools is-views">${segment(T("취약점 보기", "Vulnerability view"), "data-vv", [["", T("조치할 항목", "To fix")], ["services", T("실행 중인 서비스", "Running services")], ["all", T("전체 CVE", "All CVEs")], ["lens", T("사전 점검", "Early check")], ["policy", T("처리 기준", "Handling rules")]], vulnView())}<span class="rx-links"><a href="/operations/code-security">${T("코드 보안", "Code security")}</a><a href="/operations/vulnerability-risk">${T("노출 위험", "Exposure risk")}</a><a href="/settings/environment?view=vulnerability-data">${T("목록 받기 설정", "List settings")}</a></span></div>`;
    const syncButton = () => `<span class="rx-sync"><em class="rx-said" aria-live="polite">${esc(st.said || "")}</em><button type="button" class="rx-btn is-edge" data-job="sync">${T("CVE 목록 갱신", "Update CVE list")}</button></span>`;
    const picky = () => Boolean(st.rq.trim() || Object.values(st.f).some(Boolean));
    /** How many vulnerabilities of a tile fit the search and the filters. */
    function tileHits(o) {
      const f = st.f, q = st.rq.trim().toLowerCase(), p = o.at, near = [placeName(p), p.name, ...p.runs.map((r) => r.name), o.title, o.piece.name, ...(o.piece.whole ? o.files.map((x) => x.path) : [])].join(" ").toLowerCase();
      if ((f.at && f.at !== p.kind) || (f.to && !["fixed", "partly"].includes(o.fix_state)) || (f.live && !isLive(p)) || (f.open && !p.internet)) return 0;
      return o.piece.list.filter((c) => (!f.v || c.sev === f.v) && (!f.due || c.tier === f.due) && (!f.run || c.used) && (!f.kev || c.kev) && (!q || near.includes(q) || c.id.toLowerCase().includes(q))).length;
    }
    function placesBar(places) {
      const chip = (k, label) => `<button type="button" class="rx-chip" data-fset="${k}=1" aria-pressed="${st.f[k] === "1"}">${label}</button>`;
      const cves = [...new Map(places.flatMap((p) => p.all).map((c) => [c.id, c])).values()];
      const left = legend(T("심각도로 보기", "By severity"), SEV.map(([k, t]) => [k, SEV_TONE[k], tx(t), cves.filter((c) => c.sev === k).length]), (k) => `data-fset="v=${k}"`, st.f.v);
      const filters = pickFilter("at", T("모든 위치", "Every place"), [["azure", T("Azure 리소스", "Azure resources")], ["image", T("컨테이너 이미지", "Container images")], ["machine", T("VM과 웹 앱", "VMs and web apps")], ["repository", T("코드 저장소", "Code repositories")]])
        + pickFilter("due", T("조치 기한", "Deadline"), dueChoices())
        + chip("open", T("인터넷에 열림", "Open to the internet")) + chip("live", T("실행 중", "Running")) + chip("kev", T("실제 악용 확인", "Used in real attacks")) + chip("run", T("실행할 때 씀", "Used at run time")) + chip("to", T("수정 버전 있음", "Fixed version known"));
      return bar(left, search(T("패키지, CVE, 위치 검색", "Search package, CVE, place"), T("취약점 검색", "Search vulnerabilities"), st.rq), filterMenu(filters, [st.f.at, st.f.due, st.f.kev, st.f.run, st.f.to, st.f.live, st.f.open]));
    }
    /** Rectangles whose areas follow the numbers, as square as possible. */
    function treemap(items, w, h) {
      const total = items.reduce((s, o) => s + o.n, 0), out = [], todo = items.map((o) => ({ o, a: (o.n / total) * w * h }));
      let x = 0, y = 0;
      while (todo.length) {
        const rw = w - x, rh = h - y, side = Math.min(rw, rh), sum = (l) => l.reduce((t, i) => t + i.a, 0);
        const worst = (l) => { const s = sum(l); return Math.max(...l.map((i) => Math.max((side * side * i.a) / (s * s), (s * s) / (side * side * i.a)))); };
        const line = [todo.shift()];
        while (todo.length && worst([...line, todo[0]]) <= worst(line)) line.push(todo.shift());
        const thick = sum(line) / side;
        let at = 0;
        for (const i of line) {
          const long = i.a / thick;
          out.push(rw >= rh ? { o: i.o, x, y: y + at, w: thick, h: long } : { o: i.o, x: x + at, y, w: long, h: thick });
          at += long;
        }
        if (rw >= rh) x += thick; else y += thick;
      }
      return out;
    }
    function placeMap(p) {
      const wide = st.all[`s:${p.key}`] || p.tiles.length <= MAX_TILES + 2 || p.tiles.slice(MAX_TILES).some((o) => o.id === st.open) || picky(), shown = wide ? p.tiles : p.tiles.slice(0, MAX_TILES), rest = p.tiles.length - shown.length;
      const flat = shown.every((o) => tileN(o) === 1), W = 1000, H = flat ? 90 * Math.ceil(shown.length / 4) : Math.max(p.count > 120 ? 300 : 260, shown.length * 5);
      const boxes = treemap(shown.map((o) => ({ o, n: tileN(o) || 1 })), W, H);
      const tile = ({ o: { o }, x, y, w, h }) => {
        const n = tileN(o), hits = tileHits(o), sev = worstOf(o.piece.list), name = o.piece.name;
        return `<button type="button" class="vx-tile is-${SEV_TONE[sev] || "low"}${hits ? "" : " is-dim"}${w * h < 2600 || w < 52 ? " is-small" : ""}" data-open="${esc(o.id)}" aria-expanded="${st.open === o.id}" style="left:${(x / W) * 100}%;top:${(y / H) * 100}%;width:${(w / W) * 100}%;height:${(h / H) * 100}%" title="${esc(`${name}${o.piece.version ? ` ${o.piece.version}` : ""}\n${cveN(n)}, ${sevName(sev)}`)}" aria-label="${esc(`${name}, ${cveN(n)}, ${sevName(sev)}`)}"><span><b>${esc(name)}</b>${flat ? "" : `<em>${num(hits || n)}</em>`}</span></button>`;
      };
      const subs = p.kind === "azure" ? subsOf(p.resources) : [], top = p.fixes.find((o) => o.fix_state !== "none_published") || p.fixes[0];
      const note = [p.kind === "azure" ? nameList(subs) : placeKind(p), p.kind === "machine" ? [p.runs[0]?.group, subOf(p.runs[0]?.id)].filter(Boolean).map(esc).join(" · ") : "", runText(p), checkedAt(p), p.internet ? `<b>${openText(p)}</b>` : "", p.whole > p.count ? `<button type="button" class="rx-link" data-vv="services">${T(`심한 순서로 ${num(p.count)}개만 표시, 전체 보기`, `Worst ${num(p.count)} shown, see all`)}</button>` : "", p.gap ? `<b>${T("일부 패키지 확인 못 함", "Some packages not checked")}</b>` : "", p.stale ? `<b>${T("다시 검사 필요", "Check again")}</b>` : ""].filter(Boolean).join(" · ");
      return `<section class="vx-place${p.stale ? " is-old" : ""}"><header><span class="rx-ic">${placeIcon(p)}</span><div><h3>${esc(placeName(p))}</h3><p>${note}</p></div><strong>${num(p.whole || p.count)}<small>${T("개", "")}</small></strong></header><div class="vx-map" style="--h:${H}px">${boxes.map(tile).join("")}</div><footer>${T("먼저 할 조치", "Do first")}: <button type="button" class="rx-link" data-open="${esc(top.id)}">${esc(top.title)}</button><span>${solves(top)}</span>${rest ? `<button type="button" class="rx-link" data-sheet-more="${esc(p.key)}">${T(`지도에 ${num(rest)}개 더 표시`, `Show ${num(rest)} more on the map`)}</button>` : ""}</footer></section>`;
    }
    const gapTitle = (l) => T(`다 검사하지 못한 이미지 ${num(l.length)}개`, `${many(l.length, "image")} not fully checked`);
    /** What is not proven and what is no vulnerability. It is never added to the number above. */
    const aside_ = () => {
      const d = st.vx, l = [];
      if (d.unconfirmed) l.push({ id: "vx:unsure", pane: "unsure", title: T(`Defender가 알린 ${cveN(d.unconfirmed)}`, `${cveN(d.unconfirmed)} reported by Defender`), why: T("영향받는 리소스를 확인하지 못함", "No affected resource is known"), state: T("확인 필요", "To check") });
      const gaps = d.unchecked_images || [];
      if (gaps.length) l.push({ id: "vx:gap", pane: "gap", raw: gaps, title: gapTitle(gaps), why: T("나오지 않은 취약점이 있을 수 있음", "They may have vulnerabilities that were not found"), state: T("확인 필요", "To check") });
      if (dark().length && d.at.some((p) => p.kind === "image")) l.push({ id: "vx:dark", pane: "dark", title: T(`실행 중인 이미지를 읽지 못한 AKS ${num(dark().length)}개`, `${many(dark().length, "AKS cluster")} whose images could not be read`), why: dark().slice(0, 3).join(", "), state: T("확인 필요", "To check") });
      if (d.unmaintained.length) l.push({ id: "vx:unkept", pane: "unkept", raw: d.unmaintained, title: T(`관리가 끝난 패키지 ${num(d.unmaintained.length)}개`, many(d.unmaintained.length, "package without a maintainer", "packages without a maintainer")), why: T("지금 알려진 취약점은 없음", "No known vulnerability now"), state: T("참고", "For information") });
      return l;
    };
    function placesView() {
      needPlaces();
      needServices();
      const title = T("취약점", "Vulnerabilities");
      if (!st.vx) return hero(title, "", syncButton()) + vulnViews() + (st.err.vx ? failed() : skel);
      const d = st.vx, places = d.at, side = aside_(), kev = new Set(places.flatMap((p) => p.all).filter((c) => c.kev).map((c) => c.id)).size, open = places.filter((p) => p.internet).length;
      st.pane = places.flatMap((p) => p.fixes.concat(p.tiles)).concat(side);
      // What was open may be fixed since then.
      if (st.open && !st.pane.some((o) => o.id === st.open)) st.open = null;
      const facts_ = places.length ? [kev ? T(`실제 공격에 쓰인 취약점 ${num(kev)}개`, `${num(kev)} used in real attacks`) : T("실제 공격에 쓰인 취약점 없음", "None used in real attacks"), open ? T(`인터넷에 열린 곳 ${num(open)}곳`, `${many(open, "place")} open to the internet`) : T("인터넷에 열린 곳은 확인되지 않음", "No place known to be open to the internet")] : [];
      const gaps = d.unchecked_images || [], gapLink = gaps.length ? `<button type="button" class="rx-link" data-open="vx:gap">${gapTitle(gaps)}</button>` : "";
      if (gapLink) facts_.push(gapLink);
      const blind = (st.sv?.services || []).filter((s) => s.state === "unchecked" && !s.off && !s.of_platform).length;
      if (blind) facts_.push(`<button type="button" class="rx-link" data-vv="services">${T(`확인 못 한 서비스 ${num(blind)}개`, `${many(blind, "service")} not checked`)}</button>`);
      if (st.err.services) facts_.push(T("실행 중인 서비스의 확인 상태를 읽지 못함", "What was checked in running services could not be read"));
      const unread = d.azure_read ? "" : `<p class="rx-scope">${T("Azure 리소스의 취약점은 지금 읽지 못했습니다. 아래에는 이미지와 코드의 결과만 있습니다.", "The vulnerabilities of Azure resources could not be read now. Only images and code are shown below.")}</p>`;
      const head = hero(places.length ? T(`<b>${num(places.length)}곳</b>에 취약점 <b>${num(d.total)}개</b>`, `<b>${num(d.total)}</b> ${d.total === 1 ? "vulnerability" : "vulnerabilities"} in <b>${num(places.length)}</b> ${places.length === 1 ? "place" : "places"}`) : title, `${facts_.join(" · ")}${facts_.length ? "<br>" : ""}<small class="vx-sync">${syncText(st.ref || {})}</small>`, syncButton()) + wholeEstate() + unread + vulnViews();
      const rest = side.length && !picky() ? `<h3 class="rx-h">${T("위 숫자에 넣지 않은 항목", "Not counted above")}</h3>${box(side, "ask")}` : "";
      // "Nothing was found" is only said after a check.
      if (!places.length) return head + split(`<div class="rx-list"><div class="rx-empty">${d.checked ? (gaps.length ? T("확인한 패키지에서는 취약점이 나오지 않았습니다. 확인하지 못한 패키지가 있어 안전하다고 볼 수 없습니다.", "No vulnerability was found in the packages that were checked. Others were not checked, so this does not mean that all is safe.") : st.ref?.doubt ? T("지금 가진 목록으로는 취약점이 나오지 않았습니다. 새 목록을 받은 뒤 다시 확인하세요.", "The list of now shows no vulnerability. Check again after a new list is received.") : T("검사한 곳에서 취약점이 나오지 않았습니다.", "The checks found no vulnerability.")) : `${T("아직 취약점을 검사하지 않았습니다.", "Nothing has been checked for vulnerabilities yet.")} <a class="rx-btn" href="/operations/code-security">${T("검사할 저장소와 이미지 정하기", "Choose repositories and images")}</a>`}</div></div>${rest}`);
      const hits = picky() ? places.filter((p) => p.tiles.some(tileHits)) : places, first = st.all["s:places"] || hits.length <= FIRST_PLACES + 1 ? hits : hits.filter((p, i) => i < FIRST_PLACES || p.fixes.concat(p.tiles).some((o) => o.id === st.open));
      const more = hits.length > first.length ? `<button type="button" class="sh-more" data-sheet-more="places">${T(`${num(hits.length - first.length)}곳 더 보기`, `Show ${num(hits.length - first.length)} more`)}</button>` : "";
      return head + split(`${placesBar(places)}${hits.length ? `<div class="vx-places">${first.map(placeMap).join("")}</div>${more}` : `<div class="rx-list">${nothing()}</div>`}${rest}`);
    }

    // ---- the panel of one change ----
    // What to type for the usual package managers. A name with other characters gets no command, because it is copied into a shell.
    const COMMAND = { pip: (o) => `pip install --upgrade "${o.name}${o.to ? `>=${o.to}` : ""}"`, "Node.js": (o) => `npm update ${o.name}` };
    COMMAND.Python = COMMAND.pip;
    const FILE_COMMAND = [[/go\.mod$/, "go get -u ./... && go mod tidy"], [/Cargo\.lock$/, "cargo update"], [/package-lock\.json$/, "npm audit fix"]];
    const APT = "sudo apt-get update && sudo apt-get upgrade";
    const OS_COMMAND = { ubuntu: APT, debian: APT, rpm: "sudo dnf upgrade", azurelinux: "sudo dnf upgrade", suse: "sudo zypper patch" };
    const commandOf = (o) => (o.at.kind === "machine" ? (o.kind === "base" ? OS_COMMAND[String(o.ecosystem).toLowerCase()] || "" : "") : o.kind === "base" ? "docker build --pull ." : o.kind === "file" ? FILE_COMMAND.find(([re]) => re.test(o.name))?.[1] : /^[@\w][\w./-]*$/.test(o.name) && /^[\w.+-]*$/.test(o.to) ? COMMAND[o.ecosystem]?.(o) : "");
    const DEFENDER = "https://portal.azure.com/#view/Microsoft_Azure_Security/SecurityMenuBlade/~/5";
    const defenderLink = () => `<div class="rx-act"><a class="rx-btn is-main" href="${DEFENDER}" target="_blank" rel="noopener">${T("Defender 권장 사항 열기", "Open Defender recommendations")}</a></div>`;
    const cveLink = (id) => (/^CVE-/.test(id) ? `<button type="button" class="rx-link" data-cve="${esc(id)}">${esc(id)}</button>` : outside(/^GHSA-/.test(id) ? `https://github.com/advisories/${encodeURIComponent(id)}` : /^RUSTSEC-/.test(id) ? `https://rustsec.org/advisories/${encodeURIComponent(id)}.html` : /^GO-/.test(id) ? `https://pkg.go.dev/vuln/${encodeURIComponent(id)}` : `https://osv.dev/vulnerability/${encodeURIComponent(id)}`, esc(id)));
    const cveLine = (c) => `<li>${cveLink(c.id)}<span>${rated({ severity_source: c.src }, sevName(c.sev))}${c.cvss ? ` ${esc(c.cvss)}` : ""}${c.kev ? T(", 실제 악용", ", used in attacks") : c.used ? T(", 실행할 때 씀", ", used at run time") : ""}</span></li>`;
    const firstFive = (l, line, key) => `<ul class="rx-res">${l.slice(0, 5).map(line).join("")}</ul>${l.length > 5 ? `<details data-keep="${key}"><summary>${T(`${num(l.length - 5)}개 더 보기`, `Show ${num(l.length - 5)} more`)}</summary><ul class="rx-res">${l.slice(5).map(line).join("")}</ul></details>` : ""}`;
    /** What a click on "check again" said last, by place. */
    const rescans = {};
    function rescanPart(p) {
      if (p.kind === "azure") return "";
      if (p.kind === "machine") return `<div class="rx-act">${svLink(svApprove(), T("승인하고 다시 읽기", "Approve and read again"), p.stale, true)}</div>`;
      const run = rescans[p.key] || {};
      if (!p.can_check) return `<p class="rx-rest">${p.recheck === "no_source" ? T("저장소의 폴더가 등록되지 않아 여기서 검사할 수 없습니다.", "The folder of this repository is not registered, so it cannot be checked from here.") : T("등록되지 않은 저장소라 여기서 검사할 수 없습니다.", "This repository is not registered, so it cannot be checked from here.")}</p><div class="rx-act"><a class="rx-btn${p.stale ? " is-main" : ""}" href="/governance/repositories">${T("저장소 설정 열기", "Open the repository settings")}</a></div>`;
      return `<div class="rx-act"><button type="button" class="rx-btn${p.stale || (p.gap && gapWay(p.gap) === "again") ? " is-main" : ""}" data-rescan="${esc(p.key)}"${run.on ? ' disabled aria-busy="true"' : ""}>${run.on ? T("검사 중", "Checking") : T("다시 검사", "Check again")}</button><p class="rx-said" aria-live="polite">${esc(run.said || "")}</p></div>`;
    }
    /** When this is checked again, or why it is not. */
    function nextCheck(p) {
      if (p.kind === "azure") return T("다음 검사는 Defender가 정함", "Defender decides when it checks again");
      if (p.kind === "machine") return T("새 목록이 나오면 자동으로 비교하고, 프로그램은 승인할 때마다 다시 읽음", "compared with new lists by itself, and read again after each approval");
      const at = Date.parse(p.next_check_at || "");
      if (at) return at - Date.now() < 3600000 ? T("다음 검사는 곧 시작", "the next check starts soon") : T(`다음 ${when(at)}`, `next ${when(at)}`);
      return p.recheck === "schedule_off" ? T("정기 검사가 꺼져 있음", "regular checks are off") : p.recheck === "no_source" && p.kind === "image" ? T("파일로 올린 이미지라 자동으로 검사하지 않음", "an image from a file is not checked again by itself") : T("예정된 검사 없음", "none planned");
    }
    const scanNow = (what, body) => call(`/api/v1/operations/code-security/${what}`, "POST", body, { "X-FDAI-Operator": "console-operator", "X-Requested-With": "XMLHttpRequest" });
    const scanError = (e) => (e.status === 429 ? T("다른 검사가 진행 중입니다. 끝난 뒤 다시 시도하세요.", "Another check is running. Try again when it is done.") : [0, 401, 403].includes(e.status) ? whyNot(e) : T("검사하지 못했습니다. 이전 결과를 그대로 표시합니다.", "The check did not finish. The earlier result stays."));
    async function rescan(key) {
      const p = st.vx.at.find((x) => x.key === key), image = p.kind === "image", id = st.open;
      rescans[key] = { on: true, said: T("최대 몇 분이 걸립니다. 다른 화면을 봐도 계속됩니다.", "This takes up to a few minutes and goes on if you leave.") };
      again();
      try {
        const done = await scanNow(image ? "scan-image" : "scans", image ? { image_target: p.name, repo_id: p.repo } : { repo_id: p.repo });
        if (done?.data?.waits) {
          rescans[key] = { said: T("이미지를 읽었습니다. 취약점 목록을 받으면 자동으로 비교합니다. 그때까지 이전 결과를 표시합니다.", "The image was read. It is compared by itself when the vulnerability list has arrived. The earlier result stays until then.") };
          return again();
        }
        rescans[key] = { said: T("검사를 마쳤습니다.", "The check is done.") };
        await loadPlaces(true);
        if (!st.err.vx && !st.vx.at.some((x) => x.fixes.concat(x.tiles).some((o) => o.id === id))) toast(T(`검사를 마쳤습니다. ${placeName(p)}에서 이 취약점은 더 나오지 않습니다.`, `The check is done. It no longer finds this in ${placeName(p)}.`));
      } catch (e) {
        rescans[key] = { said: scanError(e) };
      }
      if (st.tab === "vuln") again();
    }
    const fixBody = (o) => {
      const p = o.at, azure = o.kind === "azure", why = fixWhy(o), due = fixDue(o), n = o.list.length, cmd = commandOf(o), from = o.from.join(", ");
      const what = azure ? T(`Defender for Cloud가 ${placeName(p)}에서 이 취약점을 찾았습니다.`, `Defender for Cloud found these in ${placeName(p)}.`)
        : o.kind === "base" && p.kind === "machine" ? T(`운영체제 패키지 ${num(o.packages.length)}개에 취약점이 있습니다.`, `${many(o.packages.length, "OS package")} ${o.packages.length === 1 ? "has" : "have"} vulnerabilities.`)
        : o.kind === "base" ? T(`이미지에 들어 있는 OS 패키지 ${num(o.packages.length)}개에 취약점이 있습니다.`, `${many(o.packages.length, "OS package")} in the image ${o.packages.length === 1 ? "has" : "have"} vulnerabilities.`) + ({ fixed: T(" 이미지 하나를 바꾸면 한 번에 해결됩니다.", " One new image removes them together."), partly: T(" 이미지를 바꾸면 일부가 해결됩니다.", " A new image removes some of them.") }[o.fix_state] || "")
          : o.kind === "file" ? T("이 파일의 패키지에 알려진 취약점이 있습니다. 검사 기록에 패키지 이름이 없습니다.", "Packages in this file have known vulnerabilities. The check did not record their names.")
            : T(`${o.name}${from ? ` ${from}` : ""}에 알려진 취약점이 있습니다.`, `${o.name}${from ? ` ${from}` : ""} has known vulnerabilities.`);
      const none = o.fix_state === "none_published";
      const how = azure ? tx(azKind(p)[3])
        : none ? T("고쳐진 버전이 아직 나오지 않았습니다. 쓰지 않는 패키지라면 지우고, 써야 한다면 새 버전이 나올 때까지 인터넷 접근을 막으세요.", "No fixed version was published yet. Remove the package if nobody needs it. Otherwise keep it away from the internet until a new version is out.")
        : p.kind === "machine" ? (o.kind === "base" ? T("운영체제의 업데이트를 설치하고, 필요하면 다시 시작하세요.", "Install the updates of the operating system, and restart when it asks for it.") : T(`${o.name} 버전을 ${o.to ? `${o.to} 이상` : "최신"}으로 올린 뒤 이것을 쓰는 앱을 다시 시작하세요.`, `Move ${o.name} to ${o.to ? `${o.to} or later` : "the latest version"} and restart the apps that use it.`))
        : o.kind === "base" ? T("최신 베이스 이미지를 받아 다시 빌드하고 배포하세요.", "Pull the latest base image, build again, and deploy.")
          : o.to && o.kind === "package" ? T(`${o.name} 버전을 ${o.to} 이상으로 올리고 다시 빌드하세요.`, `Move ${o.name} to ${o.to} or later and build again.`) : T("최신 버전으로 올리고 다시 빌드하세요. 고쳐진 버전 번호는 검사 기록에 없습니다.", "Move to the latest version and build again. The check did not record which version has the fix.");
      const it = o.piece && !o.piece.whole ? o.piece : null;
      const chosen_ = !it ? "" : it.resource ? placeList(T("고른 리소스", "Selected resource"), [it.resource], 1) + firstFive(it.list, cveLine, "piece") : `<h4>${azure ? T("고른 취약점", "Selected vulnerability") : `${esc(it.name)} ${esc(it.version || "")}`}</h4>${firstFive(it.list, cveLine, "piece")}`;
      const on = nowOn(p), starts = p.runs.filter((r) => r.start_only);
      const runs = p.runs.length ? placeList(T(`실행 중인 리소스 ${num(on.length)}개`, `Running in ${many(on.length, "resource")}`), on, on.length)
        + placeList(T(`시작할 때만 실행하는 리소스 ${num(starts.length)}개`, `Runs only at the start of ${many(starts.length, "resource")}`), starts, starts.length, on.length > 0)
        + (starts.length ? `<p class="rx-rest">${T("리소스가 시작할 때 준비 작업을 하고 끝나는 이미지입니다. 외부에서 접속할 수 없지만, 다음에 시작할 때 다시 실행됩니다.", "This image prepares the start of the resource and then ends. Nobody can connect to it from outside, but it runs again at the next start.")}</p>` : "")
        : `<h4>${T("실행 중인 리소스", "Running in")}</h4><p>${p.kind !== "image" ? T("모름. 저장소의 코드가 어디에서 실행되는지는 확인하지 않습니다.", "Not known. FDAI does not check where the code of a repository runs.")
          : !p.running_known ? T("모름. 리소스 목록을 불러오지 못했습니다.", "Not known. The list of resources could not be read.")
            : dark().length ? T(`모름. FDAI가 읽은 리소스에는 없지만, ${nameList(dark())}에서 무엇이 실행되는지 읽지 못했습니다.`, `Not known. No resource that FDAI could read runs it, but what runs in ${nameList(dark())} could not be read.`)
              : T("없음. FDAI가 읽은 리소스 가운데 이 이미지를 실행하는 것이 없습니다.", "None. No resource that FDAI reads runs this image.")}</p>`;
      const where_ = p.kind === "machine" ? placeList(T("대상", "Where"), p.runs, 1) : azure ? placeList(T("대상", "Resources"), p.resources, p.resource_count)
        : `<h4>${T("대상", "Where")}</h4><ul class="rx-res"><li>${ic(p.kind === "image" ? "pkg" : "log")}<b>${esc(p.name)}</b><span>${placeKind(p)}</span></li>${p.kind === "image" ? "" : o.files.map((x) => `<li>${ic("log")}<b>${esc(x.path)}</b></li>`).join("")}</ul>${runs}`;
      const check = p.kind === "machine" ? T("업데이트한 뒤 다시 읽어서 이 취약점이 나오지 않으면 목록에서 사라집니다.", "When a new read after the update no longer finds them, they leave the list.") : azure ? T("조치한 뒤 Defender가 다시 검사하면 목록에서 사라집니다.", "It leaves the list after Defender has checked again.") : T("다시 검사해서 이 취약점이 나오지 않으면 목록에서 사라집니다.", "When a new check no longer finds them, they leave the list.");
      return `<p class="rx-lead">${esc(what)}</p>${p.stale ? `<p class="vx-old">${T(`${checkedAt(p)}한 결과입니다. 이미 고쳤을 수 있으니 먼저 다시 검사하세요.`, `${checkedAt(p)}. It may be fixed already, so check again first.`)}</p>` : ""}${p.gap ? `<p class="vx-old">${T("이 이미지에는 여기 없는 취약점이 더 있을 수 있습니다.", "This image may have more vulnerabilities than shown here.")} ${p.gap.gaps.map((g) => esc(gapText(g))).join(" ")}</p>` : ""}
        <div class="vx-sum"><span><b>${num(n)}</b>${o.fix_state === "fixed" ? T("해결되는 취약점", "Vulnerabilities removed") : T("관련 취약점", "Vulnerabilities")}</span><span><b>${dueText(due)}</b>${T("권장 기한", "Suggested deadline")}</span><span><b>${o.to && o.kind === "package" ? esc(o.to) : FIX_STATE[o.fix_state] ? tx(FIX_STATE[o.fix_state]) : T("기록 없음", "Not recorded")}</b>${T("수정 버전", "Fixed version")}</span></div>
        ${sevBar(o.list)}<p class="rx-rest">${sevLine(o.list)}</p>
        <h4>${T("조치 방법", "How to fix")}</h4><p>${esc(how)}</p>${cmd && !none ? `<div class="vx-cmd"><code>${esc(cmd)}</code><button type="button" class="rx-link" data-cmd="${esc(cmd)}">${T("복사", "Copy")}</button></div>` : ""}${azure ? defenderLink() : ""}
        ${chosen_}
        ${why.length ? `<h4>${T("먼저 할 이유", "Why now")}</h4><p>${esc(why.join(", "))}</p>` : ""}
        ${where_}
        <h4>${T("조치 후 확인", "After the fix")}</h4><p>${check}</p><p class="rx-rest">${p.observed_at ? `${T("마지막 검사", "Last check")} ${when(Date.parse(p.observed_at))}` : checkedAt(p)}, ${nextCheck(p)}</p>
        ${rescanPart(p)}
        ${o.kind === "base" ? `<h4>${T(`패키지 ${num(o.packages.length)}개`, many(o.packages.length, "package"))}</h4>${firstFive(o.packages, (k) => `<li><b>${esc(k.name)}</b><span>${T(`${num(k.cves.length)}개`, num(k.cves.length))}, ${sevName(worstOf(o.list.filter((c) => k.cves.includes(c.id))))}</span></li>`, "pkgs")}` : ""}
        <h4>${cveN(n)}</h4>${firstFive(o.list, cveLine, "cves")}`;
    };
    function unsureBody() {
      const all = [...(st.vx.unconfirmed_cves || [])].sort((a, b) => (rank[a.severity] ?? 9) - (rank[b.severity] ?? 9)), named = all.filter((x) => x.reason === "resource_not_in_inventory"), rest = all.filter((x) => x.reason !== "resource_not_in_inventory");
      const hits = [...new Map(named.flatMap((x) => x.resources || []).map((r) => [r.id, { ...r, group: groupOf(r) }])).values()];
      const line = (x) => `<li>${cveLink(x.cve)}<span>${[x.severity ? sevName(x.severity) : T("심각도 모름", "Severity not known"), x.resources?.length ? nameList(x.resources.map((r) => r.name), 1) : ""].filter(Boolean).join(", ")}</span></li>`;
      const group = (title, l, key) => (l.length ? `<h4>${title}</h4>${firstFive(l, line, key)}` : "");
      return lead(T(`Defender for Cloud가 알렸지만 FDAI가 아는 리소스와 연결하지 못했습니다. 위의 ${num(st.vx.total)}개에 더하지 않았습니다.`, `Defender for Cloud reported these, but they match no resource that FDAI knows. They are not part of the ${num(st.vx.total)} above.`))
        + part(T("할 일", "What to do"), hits.length ? T("아래 리소스가 아직 있는지 확인하세요. 지운 리소스라면 Defender가 다시 검사한 뒤 사라집니다.", "Check whether the resources below still exist. Deleted ones go away after Defender has checked again.") : T("Defender for Cloud에서 영향받는 리소스를 확인하세요. 리소스가 확인되면 지도에 나타납니다.", "Look up the affected resources in Defender for Cloud. Once a resource is known, they appear on the map.")) + defenderLink()
        + placeList(T("Defender가 알려 준 리소스", "Resources that Defender named"), hits, hits.length)
        + group(T("FDAI 목록에 없는 리소스의 취약점", "On resources that FDAI does not know"), named, "named") + group(T("리소스 기록이 없는 취약점", "Without a recorded resource"), rest, "bare");
    }
    const darkBody = () => lead(T("이 클러스터에서 어떤 이미지가 실행되는지 모릅니다. 그래서 취약한 이미지가 실행 중이어도 지도에 나타나지 않습니다.", "It is not known which images run in these clusters. A vulnerable image that runs there is not shown as running.")) + part(T("할 일", "What to do"), T("클러스터가 켜져 있는지, FDAI가 접속하고 읽을 권한이 있는지 확인하세요.", "Check that the cluster is on, and that FDAI can reach it and may read it.")) + `<h4>${T("클러스터", "Clusters")}</h4>${firstFive(dark(), (name) => `<li>${pic(azIcon("kubernetes-cluster") || GENERIC)}<b>${esc(name)}</b></li>`, "dark")}`;
    /** Why a check of an image left something open, in one sentence. */
    function gapText(g) {
      const names = g.kinds.map((k) => k.replace(/\b[a-z]/g, (c) => c.toUpperCase())).join(", ");
      if (g.available_now) return T(`검사할 때 ${names ? `${names} ` : "취약점 "}목록이 없었습니다. 지금은 있습니다.`, `The ${names || "vulnerability"} list was missing during the check. It is here now.`);
      if (g.reason === "list_missing") return T(`${names} 패키지는 취약점 목록이 없어 확인하지 못했습니다.`, `${names} packages were not checked, because there is no vulnerability list for them.`);
      if (g.reason === "release_missing") return T(`${names || "이 운영체제"} 버전은 취약점 목록에 없어 확인하지 못했습니다.`, `${names || "This version of the operating system"} was not checked, because the vulnerability list does not have this version.`);
      if (g.reason === "packages_unread") return T("운영체제의 패키지 목록을 읽지 못했습니다.", "The packages of the operating system could not be read.");
      return T("취약점 목록이 없어 아무 패키지도 확인하지 못했습니다.", "There was no vulnerability list, so no package was checked.");
    }
    /** What closes the gaps of an image: a new check, a list, or nothing that FDAI can do. */
    const gapWay = (x) => (x.gaps.some((g) => g.available_now) ? "again" : x.gaps.some((g) => ["list_missing", "no_list"].includes(g.reason)) ? "list" : "other");
    const gapLine = (x) => `<li class="vx-gap">${ic("pkg")}<b>${esc(x.image)}</b><span>${[...x.gaps.map((g) => esc(gapText(g))), checkedAt(x)].join("<br>")}</span></li>`;
    function gapBody(o) {
      const run = rescans["vx:gap"] || {}, of = (way) => o.raw.filter((x) => gapWay(x) === way), ready = of("again"), list = of("list"), other = of("other");
      const group = (title, l, todo, act, key) => (l.length ? `<h4>${title} ${num(l.length)}${T("개", "")}</h4><p>${todo}</p>${act}${firstFive(l, gapLine, key)}` : "");
      return lead(T("일부 패키지를 확인하지 못한 이미지입니다. 취약점이 나오지 않았더라도 안전하다고 볼 수 없습니다.", "Some packages of these images were not checked. They are not known to be safe, even when nothing was found."))
        + (run.said && !ready.length ? `<p class="rx-rest" aria-live="polite">${esc(run.said)}</p>` : "")
        + group(T("다시 검사할 이미지", "To check again:"), ready, T("필요한 목록을 이제 받았습니다. 다시 검사하면 확인됩니다.", "The missing list is here now. A new check covers it."), `<div class="rx-act is-inline"><button type="button" class="rx-btn is-main" data-regap="1"${run.on ? ' disabled aria-busy="true"' : ""}>${run.on ? T("검사 중", "Checking") : ready.length > 1 ? T(`${num(ready.length)}개 모두 다시 검사`, `Check all ${num(ready.length)} again`) : T("다시 검사", "Check again")}</button><p class="rx-said" aria-live="polite">${esc(run.said || "")}</p></div>`, "gap-again")
        + group(T("목록이 필요한 이미지", "Waiting for a list:"), list, T("취약점 목록을 받은 뒤 다시 검사하세요. 인터넷에 접속할 수 없으면 Lifecycle Hub에서 취약점 자료 패키지를 적용하세요.", "Get the vulnerability list, then check again. Without internet access, apply the vulnerability data package from the Lifecycle Hub."), `<div class="rx-act is-inline"><a class="rx-btn${ready.length ? "" : " is-main"}" href="/settings/environment?view=vulnerability-data">${T("목록 받기 설정", "List settings")}</a></div>`, "gap-list")
        + group(T("FDAI로 확인할 수 없는 이미지", "Not possible with FDAI:"), other, T("다른 검사 도구로 확인하거나, 지원하는 운영체제 버전으로 이미지를 바꾸세요.", "Use another tool, or move the image to a supported version of the operating system."), "", "gap-other");
    }
    /** Checks the images whose list has arrived, one after another, because the server takes only a few at a time. */
    async function rescanGaps() {
      const l = (st.vx.unchecked_images || []).filter((x) => gapWay(x) === "again"), key = "vx:gap";
      let done = 0, failed_ = 0, waits = 0, stop = "";
      for (const x of l) {
        rescans[key] = { on: true, said: l.length > 1 ? T(`${num(l.length)}개 중 ${num(done + failed_ + 1)}번째 검사 중입니다. 이 화면을 닫으면 남은 이미지는 검사하지 않습니다.`, `Checking ${num(done + failed_ + 1)} of ${num(l.length)}. The rest is not checked if you close this page.`) : T("최대 몇 분이 걸립니다.", "This takes up to a few minutes.") };
        if (st.tab === "vuln") again();
        try { if ((await scanNow("scan-image", { image_target: x.image, repo_id: x.repo }))?.data?.waits) waits += 1; done += 1; } catch (e) {
          if ([0, 401, 403, 429].includes(e.status)) { stop = scanError(e); break; }
          failed_ += 1;
        }
      }
      rescans[key] = { said: [done && T(`이미지 ${num(done)}개를 검사했습니다.`, `${many(done, "image")} checked.`), waits && T(`그중 ${num(waits)}개는 취약점 목록을 받으면 자동으로 비교합니다.`, `${num(waits)} of them are compared by themselves when the vulnerability list has arrived.`), failed_ && T(`${num(failed_)}개는 검사하지 못했습니다.`, `${num(failed_)} could not be checked.`), stop].filter(Boolean).join(" ") };
      if (done) await loadPlaces(true);
      if (done && !st.vx.unchecked_images?.length) toast(rescans[key].said);
      if (st.tab === "vuln") again();
    }
    const unkeptBody = (o) => lead(T("새 취약점이 나와도 고쳐지지 않을 패키지입니다. 지금 고칠 문제는 아닙니다.", "New vulnerabilities in these packages will not be fixed. Nothing has to be fixed now.")) + part(T("할 일", "What to do"), T("다음에 코드를 손볼 때 관리되는 패키지로 바꾸세요.", "Move to a maintained package the next time the code is changed.")) + `<h4>${T("패키지", "Packages")}</h4><ul class="rx-res">${o.raw.map((x) => `<li><b>${esc(x.name)} ${esc(x.version)}</b><span>${esc(x.repo)}, ${esc(x.file)}</span></li>`).join("")}</ul>`;
