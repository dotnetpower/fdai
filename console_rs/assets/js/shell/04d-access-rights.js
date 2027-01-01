// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  // <fdai-rights>
  // Access rights for every screen (window.FdaiRights). An Azure role assignment is no resource: it says who has
  // which role on what. Screens show it as "demo-id-app · Key Vault 비밀 사용자 · 이 리소스 그룹" on that resource,
  // and its IDs only under the references. The server counts by the same criterion: src/repos/resource_kinds.rs.
  const FdaiRights = (() => {
    const { tx } = FdaiParts;
    const URL_ALL = "/api/v1/governance/ontology/relations/rights";
    const KEEP_MS = 300000;
    const GIVES = 2; // the role lets its holder give rights to others
    const PART = /\/providers\/microsoft\.authorization\/roleassignments\/([^/]+)$/i;
    const UUID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;
    const low = (v) => String(v ?? "").toLowerCase();
    const count = (n) => tx(`${n.toLocaleString()}건`, n.toLocaleString());

    /* The names that the Azure portal shows in Korean. Any other role keeps its own name. */
    const ROLES = {
      "owner": "소유자", "contributor": "기여자", "reader": "읽기 권한자", "user access administrator": "사용자 액세스 관리자",
      "role based access control administrator": "역할 기반 액세스 제어 관리자",
      "key vault administrator": "Key Vault 관리자", "key vault secrets user": "Key Vault 비밀 사용자", "key vault secrets officer": "Key Vault 비밀 책임자",
      "key vault reader": "Key Vault 읽기 권한자", "key vault crypto user": "Key Vault 암호화 사용자", "key vault certificates officer": "Key Vault 인증서 책임자",
      "log analytics reader": "Log Analytics 읽기 권한자", "log analytics contributor": "Log Analytics 기여자",
      "monitoring reader": "모니터링 읽기 권한자", "monitoring contributor": "모니터링 기여자",
      "cost management reader": "Cost Management 읽기 권한자", "cost management contributor": "Cost Management 기여자",
      "security reader": "보안 읽기 권한자", "security admin": "보안 관리자",
      "cognitive services user": "Cognitive Services 사용자", "cognitive services contributor": "Cognitive Services 기여자",
      "cognitive services openai user": "Cognitive Services OpenAI 사용자", "cognitive services openai contributor": "Cognitive Services OpenAI 기여자",
      "storage blob data owner": "Storage Blob 데이터 소유자", "storage blob data contributor": "Storage Blob 데이터 기여자", "storage blob data reader": "Storage Blob 데이터 읽기 권한자",
      "storage account contributor": "Storage 계정 기여자", "virtual machine contributor": "가상 머신 기여자", "network contributor": "네트워크 기여자",
      "managed identity operator": "관리 ID 운영자", "managed identity contributor": "관리 ID 기여자",
    };
    const WHO = {
      User: ["사용자", "user"], Group: ["그룹", "group"], ForeignGroup: ["외부 조직의 그룹", "group of another organization"],
      Application: ["앱", "app"], ManagedIdentity: ["관리 ID", "managed identity"], ServicePrincipal: ["앱 또는 관리 ID", "app or managed identity"],
    };
    const roleOf = (r) => tx(ROLES[low(r.role)] || r.role || "역할 기록 없음", r.role || "Role not recorded");
    const kindOf = (r) => tx(...(WHO[r.kind] || ["주체", "principal"]));
    const whoOf = (r) => r.who || (r.state === "missing" ? tx("찾을 수 없는 주체", "Principal not found") : tx(`이름 확인 못 함 (${kindOf(r)})`, `Name not read (${kindOf(r)})`));
    const iconOf = (r) => (r.kind === "ManagedIdentity" ? window.fdaiResolveAzureIcon?.("managed-identity", "", "") : "") || "/azure-icons/users.svg";
    const titleOf = (r) => `${whoOf(r)} · ${roleOf(r)}`;
    const powerOf = (r) => (r.power === GIVES ? tx("다른 사람에게 권한을 줄 수 있습니다", "May give rights to others") : r.power ? tx("모든 리소스를 바꿀 수 있습니다", "May change every resource") : tx("정해진 작업만 할 수 있습니다", "Only the listed operations"));
    const badgeOf = (r) => (r.state === "missing" ? { text: tx("주체 없음", "No principal"), tone: "neutral" } : r.power === GIVES ? { text: tx("권한 부여 가능", "May give rights"), tone: "human" } : r.power ? { text: tx("모두 변경 가능", "May change all"), tone: "human" } : null);
    // Rights that open the most stand first, and those of nobody after the others of their kind.
    const order = (a, b) => b.power - a.power || (a.state === "missing") - (b.state === "missing") || roleOf(a).localeCompare(roleOf(b)) || whoOf(a).localeCompare(whoOf(b), undefined, { numeric: true });

    function scopeOf(r) {
      const over = /\/managementgroups\/([^/]+)/i.exec(r.scope || r.id)?.[1];
      // Azure gives the group at the top the ID of the tenant; every other one has a name.
      if (over) return UUID.test(over) ? tx("최상위 관리 그룹", "Root management group") : tx(`관리 그룹 ${over}`, `Management group ${over}`);
      if (r.scope === "/") return tx("조직 전체", "Whole organization");
      const [, group, path] = /^[^/]+(?:\/resource-group\/([^/]+))?(?:\/providers\/(.+))?$/i.exec(r.base) || [];
      // "kv-app · db-password": the secret of a vault belongs to that vault.
      if (path) { const names = path.split("/").slice(2).filter((_, i) => i % 2 === 0); return names.length > 1 ? `${names[0]} · ${names.at(-1)}` : names[0] || path; }
      if (group) return tx(`리소스 그룹 ${group}`, `Resource group ${group}`);
      return tx(`구독 ${FdaiParts.where.subscription(r.base)}`, `Subscription ${FdaiParts.where.subscription(r.base)}`);
    }

    /* ── Reading ── */
    let kept = null;
    let asked = null;
    // `at` is the ID of what the right is given on, `base` the same with its letters as they were read.
    function learn(d) {
      const all = d.items.map((r) => {
        const over = /\/inherited\//i.test(r.id) || r.scope === "/";
        const base = over ? r.id.split("/")[0] : r.id.replace(PART, "");
        return { ...r, base, at: low(base), over, guid: low(PART.exec(r.id)?.[1]) };
      });
      kept = { read: Date.now(), names: d.names, needs: d.needs || [], all, by: new Map(all.map((r) => [low(r.id), r])) };
      return kept;
    }
    /** All rights with the names of their holders. Read once and kept for some minutes. */
    function load() {
      if (kept && Date.now() - kept.read < KEEP_MS) return Promise.resolve(kept);
      asked ||= FdaiParts.fetchJson(URL_ALL).then((got) => {
        const d = got.data || got;
        if (d.measurement_status !== "measured") throw new Error(tx("데이터베이스가 답하지 않았습니다.", "The database did not answer."));
        return learn(d);
      }).finally(() => { asked = null; });
      return asked;
    }

    // The narrowest read permission of Microsoft Graph for each kind of principal.
    const needOf = (r) => ({ User: "User.ReadBasic.All", Group: "Group.ReadBasic.All" }[r.kind] || "Application.Read.All");
    /** Why a name is missing and what helps. "" when all names were read. */
    function namesNote(rights) {
      const list = [].concat(rights || []);
      const unread = list.filter((r) => r.state === "unread");
      if (!unread.length) return list.length === 1 && list[0].state === "missing" ? tx("디렉터리에 이 ID가 없습니다. 지워졌거나 다른 조직의 주체입니다.", "The directory does not hold this ID. It was deleted or belongs to another organization.") : "";
      if (kept?.names === "signed_out") return tx("콘솔이 Azure에 로그인되어 있지 않아 이름을 불러오지 못했습니다. 로그인한 뒤 새로 고치세요.", "The Console is not signed in to Azure, so names could not be read. Sign in and refresh.");
      if (kept?.names === "unreachable") return tx("Microsoft Graph에 연결하지 못해 이름을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.", "Microsoft Graph could not be reached, so names could not be read. Try again in a moment.");
      const need = [...new Set(unread.map(needOf))].join(", ");
      return tx(`이름을 읽을 권한이 없습니다. 관리자가 콘솔의 관리 ID에 Microsoft Graph 읽기 권한 ${need}을 허용하면 이름이 나옵니다.`, `The permission to read names is missing. They appear when an administrator grants the Console's managed identity the Microsoft Graph read permission ${need}.`);
    }

    /* ── Which rights belong to what ── */
    // A management group is read once for every subscription, so the same right can come several times.
    function once(list) {
      const seen = new Set();
      return list.filter((r) => { const key = `${r.guid}|${r.over ? "" : r.at}`; return seen.has(key) ? false : seen.add(key); }).sort(order);
    }
    /** Rights on this resource, group or subscription: its own (and on its parts), those from above, and how many are given on resources inside. */
    function on(id) {
      const me = low(id).replace(/\/+$/, ""), whole = !me.includes("/providers/");
      const own = [], above = [];
      let inside = 0;
      (kept?.all || []).forEach((r) => {
        if (r.over ? r.at === me.split("/")[0] : me.startsWith(`${r.at}/`)) above.push(r);
        else if (r.at === me) own.push(r);
        else if (r.at.startsWith(`${me}/`)) { if (whole) inside += 1; else own.push(r); }
      });
      return { own: once(own), above: once(above), inside };
    }
    /** Rights of the principal of one right, or of the managed identity with this resource ID. */
    const heldBy = (who) => once((kept?.all || []).filter((r) => (typeof who === "string" ? low(r.holder) === low(who) : r.principal_id === who.principal_id)));
    /** Rights whose own ID or whose principal's ID is `q`. */
    const byId = (q) => { const id = low(q).trim(); return UUID.test(id) ? once((kept?.all || []).filter((r) => r.guid === id || low(r.principal_id) === id)) : []; };
    /** Name of a principal that holds a right, or "" when it holds none or its name could not be read. */
    const nameOf = (principal) => (kept?.all || []).find((r) => r.who && low(r.principal_id) === low(principal))?.who || "";
    const roleKo = (r) => ROLES[low(r.role)] || r.role || "";
    const find = (ref) => kept?.by.get(low(ref)) || null;
    /** Whether an ID or a type names a role assignment. */
    const is = (ref) => PART.test(String(ref ?? "")) || /^(authorization\.role-assignment|microsoft\.authorization\/roleassignments)$/i.test(String(ref ?? ""));

    /* ── Drawer ── */
    const FAILED = () => tx("접근 권한을 불러오지 못했습니다. 새로 고친 뒤 다시 열어 주세요.", "The access rights could not be read. Refresh and open this again.");
    const line = (r, name, sub) => ({ name, sub, icon: iconOf(r), badge: badgeOf(r), onOpen: (node) => open(r, node) });
    const HERE = { group: ["이 리소스 그룹", "this resource group"], sub: ["이 구독", "this subscription"], item: ["이 리소스", "this resource"] };

    /** Titles of the sections, for the skeletons while the rights are read. */
    const pending = (identity) => [...(identity ? [tx("이 ID가 가진 권한", "Rights of this identity")] : []), tx("접근 권한", "Access rights")];

    /** Sections for the drawer of a resource. They never fail: a problem is said in the section. */
    async function sections(id, { identity = false } = {}) {
      try { await load(); } catch (_e) { return pending(identity).map((title) => ({ title, text: FAILED() })); }
      const { own, above, inside } = on(id), out = [];
      if (identity) {
        const list = heldBy(id);
        out.push({ title: pending(true)[0], count: list.length ? count(list.length) : "", list: list.map((r) => line(r, roleOf(r), scopeOf(r))), empty: tx("받은 권한이 없습니다.", "It holds no right.") });
      }
      const here = tx(...HERE[/\/providers\//i.test(id) ? "item" : /\/resource-group\//i.test(id) ? "group" : "sub"]);
      const text = [
        own.length || !above.length ? "" : tx(`${here}에 직접 준 권한은 없고, 위에서 물려받은 권한만 있습니다.`, `No right is given on ${here} itself. All are inherited.`),
        inside ? tx(`이 안의 리소스에 따로 준 권한이 ${inside.toLocaleString()}건 더 있습니다.`, `${inside.toLocaleString()} more are given on resources inside.`) : "",
        namesNote(own),
      ].filter(Boolean).join(" ");
      // The same role of the same principal on several secrets of a vault is one line.
      const same = new Map();
      own.forEach((r) => { const key = `${r.principal_id}|${r.role}`; same.set(key, [...(same.get(key) || []), r]); });
      // What comes from above is the same for every resource below, so each place is one line.
      const places = new Map();
      above.forEach((r) => { const name = scopeOf(r); places.set(name, [...(places.get(name) || []), r]); });
      out.push({
        title: tx("접근 권한", "Access rights"), count: own.length ? count(own.length) : "", text,
        list: [
          ...[...same.values()].map(([r, ...more]) => {
            const where = r.at === low(id) ? here : scopeOf(r).split(" · ").at(-1), item = line(r, whoOf(r), `${roleOf(r)} · ${where}`);
            return more.length ? { ...item, sub: `${roleOf(r)} · ${tx(`${where} 외 ${more.length.toLocaleString()}곳`, `${where} and ${more.length.toLocaleString()} more`)}`, onOpen: (node) => openWho(r, node) } : item;
          }),
          ...[...places].map(([name, rights]) => {
            const strong = rights.filter((r) => r.power === GIVES && r.state !== "missing").length;
            return {
              name: tx(`${name}에서 상속`, `Inherited from ${name}`), icon: rights[0].over ? "/azure-icons/management-groups.svg" : /^scope-[^/]+$/.test(rights[0].base) ? "/azure-icons/subscriptions.svg" : "/azure-icons/resource-groups.svg",
              sub: [count(rights.length), strong ? tx(`권한 부여 가능 ${strong}`, `${strong} may give rights`) : ""].filter(Boolean).join(" · "),
              onOpen: (node) => openPlace(name, rights, node),
            };
          }),
        ],
        empty: tx("주어진 접근 권한이 없습니다.", "No access right is given."),
      });
      return out;
    }

    const targetOf = (r) => {
      const ref = r.base.replace(/(\/providers\/[^/]+\/[^/]+\/[^/]+)\/.+$/i, "$1");
      return r.over ? null : { name: /\/providers\//i.test(ref) ? ref.split("/").at(-1) : scopeOf(r), ref };
    };
    const portalOf = (r) => (/^\/subscriptions\//i.test(r.scope || "") ? `https://portal.azure.com/#@/resource${r.scope.replace(/(\/providers\/[^/]+\/[^/]+\/[^/]+)\/.+$/i, "$1")}/users` : "");

    /** The details of one right. `more` adds what only the calling screen knows: { links, sections, load, pending }. */
    function open(r, trigger, more = {}) {
      const others = heldBy(r).filter((x) => x.guid !== r.guid), target = targetOf(r), portal = portalOf(r);
      const audit = window.fdaiV1Selection?.buildItemUrl?.("audit", r.id);
      return FdaiParts.drawer.open({
        id: r.id, title: titleOf(r), badge: badgeOf(r), meta: tx("접근 권한", "Access right"),
        summary: [tx(`${whoOf(r)}에게 ${scopeOf(r)} 범위의 ${roleOf(r)} 역할이 있습니다.`, `${whoOf(r)} has the role ${roleOf(r)} on ${scopeOf(r)}.`), namesNote(r)],
        targets: target ? [target] : [],
        facts: [
          [tx("누구", "Who"), whoOf(r)], [tx("종류", "Kind"), kindOf(r)], [tx("역할", "Role"), roleOf(r)], [tx("할 수 있는 일", "It allows"), powerOf(r)],
          [tx("범위", "Scope"), scopeOf(r)], [tx("부여한 때", "Given on"), r.since ? window.fdaiV1Humanize.timestamp(r.since) : null, tx("시각이 없습니다", "no time was recorded")],
        ],
        next: {
          text: r.state === "missing" ? tx("쓰는 곳이 없으면 Azure에서 이 권한을 지우세요.", "Remove this right in Azure if nothing uses it.") : r.power ? tx("이 권한이 아직 필요한지 확인하세요.", "Check whether this right is still needed.") : tx("할 일은 없습니다.", "Nothing needs to be done."),
          links: [
            ...(portal ? [{ label: tx("Azure Portal에서 권한 보기", "Show the rights in the Azure portal"), href: portal }] : []),
            ...(more.links || []),
            ...(audit ? [{ label: tx("감사 기록에서 이력 보기", "History in the audit record"), href: audit }] : []),
          ],
        },
        sections: [
          ...(others.length ? [{ title: tx("이 주체의 다른 권한", "Other rights of this principal"), count: count(others.length), list: others.map((x) => line(x, roleOf(x), scopeOf(x))) }] : []),
          ...(more.sections || []),
        ],
        ...(more.load ? { load: more.load, pending: more.pending } : {}),
        refs: [[tx("로그인 이름", "Sign-in name"), r.sign_in], [tx("역할 이름", "Role name"), r.role], [tx("할당 ID", "Assignment ID"), r.guid], [tx("주체 ID", "Principal ID"), r.principal_id], [tx("범위", "Scope"), r.scope], [tx("리소스 ID", "Resource ID"), r.id]],
        context: { entity_kind: "access_right", resource_id: r.id, resource_type: "authorization.role-assignment" },
      }, trigger);
    }

    /** All rights that are given on one place above. */
    function openPlace(name, rights, trigger) {
      return FdaiParts.drawer.open({
        id: `rights:${rights[0].at}`, part: name, title: tx(`${name}의 접근 권한`, `Access rights on ${name}`),
        summary: [tx("이 안의 모든 리소스에 적용됩니다.", "They apply to every resource inside."), namesNote(rights)],
        facts: [[tx("권한", "Rights"), count(rights.length)], [tx("권한 부여 가능", "May give rights"), count(rights.filter((r) => r.power === GIVES).length)], [tx("찾을 수 없는 주체", "Principals not found"), count(rights.filter((r) => r.state === "missing").length)]],
        where: null,
        sections: [{ title: tx("접근 권한", "Access rights"), count: count(rights.length), list: rights.map((r) => line(r, whoOf(r), roleOf(r))) }],
        context: { entity_kind: "access_right" },
      }, trigger);
    }

    /** All rights of the principal of one right. */
    function openWho(r, trigger) {
      const list = heldBy(r);
      if (list.length === 1) return open(list[0], trigger);
      return FdaiParts.drawer.open({
        id: `principal:${r.principal_id}`, title: whoOf(r), badge: badgeOf(list[0]), meta: kindOf(r),
        summary: [tx(`접근 권한 ${count(list.length)}을 가지고 있습니다.`, `It holds ${count(list.length)} access rights.`), namesNote(r)],
        facts: [[tx("종류", "Kind"), kindOf(r)], [tx("역할", "Roles"), [...new Set(list.map(roleOf))].join(", ")], [tx("할 수 있는 일", "It allows"), powerOf(list[0])]],
        next: { text: r.state === "missing" ? tx("쓰는 곳이 없으면 Azure에서 이 권한들을 지우세요.", "Remove these rights in Azure if nothing uses them.") : list[0].power ? tx("넓은 권한이 아직 필요한지 확인하세요.", "Check whether the wide rights are still needed.") : tx("할 일은 없습니다.", "Nothing needs to be done.") },
        where: null,
        sections: [{ title: tx("접근 권한", "Access rights"), count: count(list.length), list: list.map((x) => line(x, roleOf(x), scopeOf(x))) }],
        refs: [[tx("로그인 이름", "Sign-in name"), r.sign_in], [tx("주체 ID", "Principal ID"), r.principal_id]],
        context: { entity_kind: "access_right", principal_id: r.principal_id },
      }, trigger);
    }

    /** Opens the right with this resource ID, also when the rights are not read yet. */
    async function openById(id, trigger, more) {
      try { await load(); } catch (_e) { window.fdaiShowToast?.(FAILED()); return false; }
      const r = find(id);
      if (r) return open(r, trigger, more);
      return FdaiParts.drawer.open({
        id, title: tx("접근 권한", "Access right"), summary: [tx("이 권한은 지금 기록에 없습니다. Azure에서 지워졌거나 아직 읽지 않았습니다.", "This right is not in the records now. It was removed in Azure or was not read yet.")],
        next: null, refs: [[tx("할당 ID", "Assignment ID"), PART.exec(id)?.[1]], [tx("리소스 ID", "Resource ID"), id]], context: { entity_kind: "access_right", resource_id: id },
      }, trigger);
    }

    return { load, on, heldBy, byId, find, is, nameOf, roleKo, order, roleOf, kindOf, whoOf, scopeOf, titleOf, iconOf, badgeOf, namesNote, count, pending, sections, open, openWho, openById, isReady: () => Boolean(kept) };
  })();
  window.FdaiRights = FdaiRights;
  // </fdai-rights>
