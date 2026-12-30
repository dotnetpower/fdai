// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Access rights: who has which role on which scope ── */
      const WHO = { User: ["사용자", "user"], Group: ["그룹", "group"], ForeignGroup: ["외부 조직의 그룹", "group of another organization"], Application: ["앱", "app"], ManagedIdentity: ["관리 ID", "managed identity"], ServicePrincipal: ["앱 또는 관리 ID", "app or managed identity"] };
      const whoKind = (r) => T(...(WHO[r.kind] || ["주체", "principal"]));
      const isRight = (n) => /^authorization\./.test(n?.type || n?.resource_type || "");
      const rightOf = (id) => ox.rights?.by.get(id);
      const whoOf = (r) => (r.who || (r.state === "missing" ? T("찾을 수 없는 주체", "Principal not found") : T(`이름을 읽지 못한 ${whoKind(r)}`, `Unnamed ${whoKind(r)}`)));
      const GIVES = 2;
      const powerText = (r) => (r.power === GIVES ? T("다른 사람에게 권한을 줄 수 있습니다", "May give rights to others") : r.power ? T("모든 리소스를 바꿀 수 있습니다", "May change every resource") : T("정해진 작업만 할 수 있습니다", "Only the listed operations"));
      function scopeOf(r) {
        const s = r.scope || "", part = s.split("/"), group = /\/resourcegroups\/([^/]+)/i.exec(s)?.[1];
        const over = /\/managementgroups\/([^/]+)/i.exec(s)?.[1];
        if (over) return T(`관리 그룹 ${over.length > 24 ? `${over.slice(0, 8)}…` : over}`, `Management group ${over.length > 24 ? `${over.slice(0, 8)}…` : over}`);
        if (s === "/") return T("조직 전체", "Whole organization");
        if (!s) return T("범위를 읽지 못했습니다", "Scope not read");
        if (group && part.length > 5) return part.at(-1);
        if (group) return T(`리소스 그룹 ${group}`, `Resource group ${group}`);
        return part.length > 3 ? part.at(-1) : T(`구독 ${P().where.nameOf(r.id) || ""}`, `Subscription ${P().where.nameOf(r.id) || ""}`).trim();
      }
      // The names come from the directory a moment later than the picture. They are read once and kept for some minutes.
      function loadRights() {
        if (ox.rights && ox.rights.at > Date.now() - STALE) return null;
        ox.rightsRead = ox.rightsRead || get(`${API}/relations/rights`).then((d) => { ox.rights = { at: Date.now(), names: d.names, needs: d.needs, by: new Map(d.items.map((r) => [r.id, r])) }; }).finally(() => { ox.rightsRead = null; });
        return ox.rightsRead;
      }
      // Strong roles stand alone, then rights of nobody, then everything else: a few cards instead of hundreds.
      const rightGroup = (r) => (r.power ? `right:${r.role}` : r.state === "missing" ? "right:?" : "right:");
      const rightOrder = (a, b) => b.power - a.power || (b.state === "missing") - (a.state === "missing") || a.role.localeCompare(b.role) || whoOf(a).localeCompare(whoOf(b));
      function countBy(list, name) { const m = new Map(); list.forEach((x) => m.set(name(x), (m.get(name(x)) || 0) + 1)); return [...m].sort((a, b) => b[1] - a[1]).map(([k, n]) => `${k} ${N(n)}`).join(", "); }
      function rightsCard(list) {
        const all = list.map((n) => rightOf(n.id)), r = all[0], roles = new Set(all.map((x) => x.role)).size, lost = all.filter((x) => x.state === "missing").length;
        const kinds = countBy(all.filter((x) => x.state !== "missing"), whoKind), rest = lost ? T(`찾을 수 없음 ${N(lost)}`, `not found ${N(lost)}`) : "";
        return {
          name: r.power ? T(`${r.role} ${N(all.length)}건`, `${r.role} × ${N(all.length)}`) : r.state === "missing" ? T(`찾을 수 없는 주체의 권한 ${N(all.length)}건`, `${N(all.length)} rights of principals not found`) : T(`그 밖의 역할 ${N(roles)}종, ${N(all.length)}건`, `${N(roles)} other roles, ${N(all.length)} rights`),
          sub: r.power || r.state !== "missing" ? [kinds, rest].filter(Boolean).join(", ") : T(`역할 ${N(roles)}종 · 지워졌을 수 있습니다`, `${N(roles)} roles · possibly deleted`),
        };
      }
      // The narrowest read permission of Microsoft Graph for each kind of principal.
      const needOf = (r) => ({ User: "User.ReadBasic.All", Group: "Group.ReadBasic.All" }[r.kind] || "Application.Read.All");
      const namesNote = (r) => {
        if (r?.state === "missing") return T("디렉터리에 이 ID가 없습니다. 지워졌거나 다른 조직의 주체입니다.", "The directory does not hold this ID. It was deleted or belongs to another organization.");
        if (r?.state === "named" || (!r && ox.rights?.names === "ok" && ![...ox.rights.by.values()].some((x) => x.state === "unread"))) return "";
        const why = ox.rights?.names;
        if (why === "signed_out") return T("콘솔이 Azure에 로그인되어 있지 않아 이름을 읽지 못했습니다. 로그인한 뒤 새로 고치세요.", "The Console is not signed in to Azure, so names could not be read. Sign in and refresh.");
        if (why === "unreachable") return T("Microsoft Graph에 연결하지 못해 이름을 읽지 못했습니다. 잠시 후 다시 시도하세요.", "Microsoft Graph could not be reached, so names could not be read. Try again in a moment.");
        const need = r ? needOf(r) : (ox.rights?.needs || []).join(", ") || "User.ReadBasic.All, Group.ReadBasic.All, Application.Read.All";
        return T(`이름을 읽을 권한이 없습니다. 관리자가 콘솔의 관리 ID에 Microsoft Graph 읽기 권한 ${need}을 허용하면 이름이 나옵니다.`, `The permission to read names is missing. They appear when an administrator grants the Console's managed identity the Microsoft Graph read permission ${need}.`);
      };
      const rightRow = (id) => { const r = rightOf(id), n = ox.net.byId.get(id), b = row(iconOf(n), whoOf(r), `${r.role} · ${scopeOf(r)}`, r.state === "missing" ? T("없음", "gone") : whoKind(r), false, () => openResource(n, b)); return b; };
      const listRights = (name, members) => sideList(name, namesNote(rightOf(members[0].id)) || namesNote() || T("하나를 고르면 상세 정보를 엽니다.", "Select one to open its details."), members.map((m) => rightOf(m.id)).sort(rightOrder).map((r) => r.id), rightRow);
      // What the detail panel of one right says first, and what else the same principal may do.
      const rightFacts = (r) => [
        [T("누구", "Who"), [whoOf(r), r.sign_in].filter(Boolean).join(" · ")], [T("종류", "Kind"), whoKind(r)], [T("역할", "Role"), r.role], [T("할 수 있는 일", "It allows"), powerText(r)],
        [T("범위", "Scope"), scopeOf(r)], [T("부여한 때", "Given on"), r.since ? hTimestamp(r.since) : null, T("시각이 없습니다", "No time was recorded")],
      ];
      function rightsOfSame(r, trigger) {
        const list = [...ox.rights.by.values()].filter((x) => x.principal_id === r.principal_id && x.id !== r.id && ox.net.byId.has(x.id)).sort(rightOrder);
        return list.length ? [{ title: T("이 주체의 다른 권한", "Other rights of this principal"), count: cnt(list.length), list: list.map((x) => ({ name: x.role, sub: scopeOf(x), onOpen: (t) => openResource(ox.net.byId.get(x.id), t instanceof Element ? t : trigger) })) }] : [];
      }

