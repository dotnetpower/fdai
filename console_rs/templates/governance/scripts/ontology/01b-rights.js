// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      /* ── Access rights: a line from who has the right to what it is given on, named by the role ──
         A right is no card of its own. The words, the names and the details are the same on every screen: FdaiRights. */
      const R = () => window.FdaiRights;
      const isRight = (n) => /^authorization\./.test(n?.type || n?.resource_type || "");
      const rightOf = (id) => R()?.find(id);
      const byRole = (kind) => /^right[:*]/.test(kind);
      // One chosen resource shows its rights by itself, a whole group or subscription only on request.
      const showsRights = () => ox.layers.has("rights") || (ox.item !== "*" && !ox.layers.has("norights") && ox.net?.byId.has(ox.item) && !isBox(ox.net.byId.get(ox.item)));
      const HERE = "here:"; // the open group or subscription as a card of its own picture, for the rights on all of it
      // The names come from the directory a moment later than the picture.
      function loadRights() { return R().load().then((d) => { ox.rights = d; }); }

      /** Every right as a line between two resources, or from a principal outside of them. */
      function rightLines() {
        const net = ox.net;
        if (ox.lines?.net === net && ox.lines.from === ox.rights) return ox.lines.list;
        const real = new Map([...net.byId.keys()].map((id) => [id.toLowerCase(), id])), seen = new Set(), list = [];
        (ox.rights?.all || []).forEach((r) => {
          const owner = r.at.replace(/(\/providers\/[^/]+\/[^/]+\/[^/]+)\/.+$/, "$1"), group = r.at.split("/providers/")[0];
          const to = [r.at, owner, group, r.at.split("/")[0]].map((x) => real.get(x)).find(Boolean); if (!to) return;
          const from = real.get(String(r.holder || "").toLowerCase()) || `who:${r.principal_id}`, key = `${from}|${to}|${r.guid}`;
          if (!seen.has(key)) { seen.add(key); list.push({ kind: `right:${R().roleOf(r)}`, from, to, r }); }
        });
        ox.lines = { net, from: ox.rights, list };
        return list;
      }
      /** The lines of the present picture. */
      function rightsHere() {
        const key = [ox.item, ...ox.open, ...ox.layers].join("|"), all = rightLines();
        if (ox.here?.key === key && ox.here.all === all) return ox.here.list;
        let list = [];
        if (showsRights()) {
          const n = ox.net.byId.get(ox.item);
          if (isBox(n)) { const inner = new Set(ox.net.all(n.id).map((x) => x.id)); list = all.filter((l) => l.to === n.id || inner.has(l.to)).map((l) => (l.to === n.id ? { ...l, to: HERE + n.id } : l)); }
          else list = all.filter((l) => [l.from, l.to].some((id) => id === ox.item || ox.open.has(id)));
        }
        ox.here = { key, all, list };
        return list;
      }
      const countRights = (n) => (!n ? 0 : isBox(n) ? ox.net.all(n.id).filter(isRight).length : ox.rights ? rightLines().filter((l) => l.from === n.id || l.to === n.id).length : (ox.net.near.get(n.id) || []).filter((l) => isRight(ox.net.byId.get(l.from)) || isRight(ox.net.byId.get(l.to))).length);

      // Strong roles stand alone, then rights of nobody, then everything else: a few cards instead of hundreds.
      function whoCard(id) {
        const list = rightsHere().filter((l) => l.from === id).map((l) => l.r).sort(R().order), r = list[0]; if (!r) return null;
        const place = P().where.keyOf(ox.item);
        return {
          id, rights: list, name: R().whoOf(r), sub: [R().kindOf(r), [...new Set(list.map((x) => R().roleOf(x)))].join(", ")].join(" · "), icon: R().iconOf(r),
          group: r.power ? `right:${r.role}` : r.state === "missing" ? "right:?" : "right:",
          band: `rights:${place}`, bandName: T("접근 권한을 가진 주체", "Who has access"), sup: place, supName: P().where.nameOf(ox.item) || "",
        };
      }
      function countBy(list, name) { const m = new Map(); list.forEach((x) => m.set(name(x), (m.get(name(x)) || 0) + 1)); return [...m].sort((a, b) => b[1] - a[1]).map(([k, n]) => `${k} ${N(n)}`).join(", "); }
      function rightsCard(members) {
        const firsts = members.map((n) => n.rights[0]), r = firsts[0], lost = firsts.filter((x) => x.state === "missing").length;
        const kinds = countBy(firsts.filter((x) => x.state !== "missing"), R().kindOf), rest = lost ? T(`찾을 수 없음 ${N(lost)}`, `not found ${N(lost)}`) : "";
        return {
          name: r.power ? T(`${R().roleOf(r)} · 주체 ${N(members.length)}개`, `${R().roleOf(r)} × ${N(members.length)}`) : r.state === "missing" ? T(`찾을 수 없는 주체 ${N(members.length)}`, `${N(members.length)} principals not found`) : T(`그 밖의 주체 ${N(members.length)}`, `${N(members.length)} other principals`),
          sub: r.power || r.state !== "missing" ? [kinds, rest].filter(Boolean).join(", ") : T("지워졌을 수 있습니다", "Possibly deleted"),
        };
      }
      function rightRow(r) { const b = row(R().iconOf(r), R().whoOf(r), `${R().roleOf(r)} · ${R().scopeOf(r)}`, R().badgeOf(r)?.text || "", false, () => R().open(r, b)); return b; }
      const listRights = (name, rights) => sideList(name, R().namesNote(rights) || T("하나를 고르면 상세 정보를 엽니다.", "Select one to open its details."), [...rights].sort(R().order), rightRow);
