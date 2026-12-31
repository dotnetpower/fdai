// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Icons of Azure types and of products from other companies (window.fdaiProducts). Both come from
     ICON_CATALOG. A product is only named by a fact from Azure: the resource provider, or the image a
     virtual machine was made from. The name of a resource proves nothing and is never read here. */
  const productIcons = (() => {
    const kinds = ICON_CATALOG.kinds, products = ICON_CATALOG.products;
    const byId = new Map(products.map((p) => [p.id, p]));
    const byProvider = new Map(products.flatMap((p) => (p.arm || []).map((a) => [a, p])));
    const byRef = new Map(); // resource -> product, for machines made from the image of a product
    const low = (v) => String(v ?? "").trim().toLowerCase();

    // The type in a resource ID, with the types of nested parts, or the value itself.
    function typeIn(value) {
      const [, rest] = low(value).match(/^.*\/providers\/(.*)$/) || [];
      if (rest === undefined) return low(value);
      const [provider, ...parts] = rest.split("/");
      return [provider, ...parts.filter((p, i) => p && i % 2 === 0)].join("/");
    }

    // The type of what an ID names: a resource, a resource group or a subscription. "" for any other value.
    function typeOfId(value) {
      const id = low(value);
      if (/\/providers\/[^/]+\/[^/]+\/[^/]/.test(id)) return typeIn(id);
      if (/\/resource-?groups?\/[^/]+\/?$/.test(id)) return "resource-group";
      return /^(scope-[0-9a-f]{8,}|(scope-[0-9a-f]+)?\/subscriptions\/[^/]+)\/?$/.test(id) ? "subscription" : "";
    }

    // The official icon of an Azure type. A part without its own icon has the one of what it belongs to.
    function azure(typeOrId) {
      for (let left = typeIn(typeOrId); left; left = left.includes("/") ? left.slice(0, left.lastIndexOf("/")) : "") {
        if (Object.hasOwn(ICON_CATALOG.azure, left)) return `/azure-icons/${ICON_CATALOG.azure[left]}.svg`;
      }
      return "";
    }

    const ofType = (typeOrId) => { const t = typeIn(typeOrId); return (t.includes("/") && byProvider.get(t.split("/")[0])) || null; };
    const ofImage = (ref) => byRef.get(low(ref)) || null;
    const of = (ref) => ofType(ref) || ofImage(ref);
    const icon = (p) => (p ? p.icon || `/vendor-icons/kind-${p.kind}.svg` : "");
    const named = (p, lang) => `${p.name} ${kinds[p.kind][lang]}`;
    // The server sends the Korean label, so the translator of the page has to know it.
    const words = Object.fromEntries(products.map((p) => [named(p, "ko"), named(p, "en")]));
    if (window.fdaiV1I18n) window.fdaiV1I18n.registerCatalog(words);
    else (window.__FDAI_I18N_DOMAIN_CATALOGS__ ||= []).push(words);

    return {
      typeIn, typeOfId, azure, ofType, ofImage, of, icon,
      // "Datadog 모니터링 서비스" for a type of another company, else "".
      label: (typeOrId) => { const p = ofType(typeOrId); return p ? named(p, low(document.documentElement.lang).startsWith("en") ? "en" : "ko") : ""; },
      // "가상 머신 · Fortinet": what the machine is, with the product that runs on it.
      withProduct: (kind, ref) => { const p = ofImage(ref); return p && !String(kind).includes(p.name) ? [kind, p.name].filter(Boolean).join(" · ") : kind; },
      learn(rows) {
        if (!Array.isArray(rows)) return;
        byRef.clear();
        rows.forEach((r) => { const p = byId.get(r?.product); if (p) [r.id, r.ref].filter(Boolean).forEach((k) => byRef.set(low(k), p)); });
      },
    };
  })();
  window.fdaiProducts = productIcons;
