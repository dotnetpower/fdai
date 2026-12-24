/** Strips active content from parsed markup before it is mounted into the editor document. */

const FORBIDDEN_TAGS = new Set([
  "script", "iframe", "frame", "object", "embed", "applet", "style", "link", "meta", "base", "form",
  "foreignobject", "animate", "animatemotion", "animatetransform", "set", "handler", "template",
]);
const URL_ATTRS = new Set(["src", "href", "xlink:href", "action", "formaction", "poster", "background", "data"]);
const SAFE_URL = /^(?:#[\w.:-]+|data:image\/(?:png|jpeg|jpg|svg\+xml|webp|gif);base64,[a-z0-9+/=\s]*)$/i;

function sanitizeAttributes(el) {
  for (const attr of [...el.attributes]) {
    const name = attr.name.toLowerCase();
    if (name.startsWith("on") || name === "srcdoc" || name === "srcset" || (URL_ATTRS.has(name) && !SAFE_URL.test(attr.value))) {
      el.removeAttribute(attr.name);
    }
  }
}

/**
 * Sanitize a parsed DOM tree, including its root element. SVG elements keep lowercase tag names,
 * so names are compared without case.
 * @param {Element} node
 * @returns {Element}
 */
export function sanitizeSlideNode(node) {
  if (FORBIDDEN_TAGS.has(node.localName.toLowerCase())) return document.createElement("div");
  const clone = node.cloneNode(true);
  sanitizeAttributes(clone);
  for (const el of [...clone.querySelectorAll("*")]) {
    if (FORBIDDEN_TAGS.has(el.localName.toLowerCase())) el.remove();
    else sanitizeAttributes(el);
  }
  return clone;
}

/** Show SVG markup inside `target` without parsing it as HTML in the live document. */
export function mountSvg(target, svgText) {
  if (!target) return;
  const root = new DOMParser().parseFromString(String(svgText ?? ""), "image/svg+xml").documentElement;
  if (root.localName !== "svg" || root.querySelector("parsererror")) {
    target.textContent = "SVG를 표시할 수 없습니다.";
    return;
  }
  target.replaceChildren(document.importNode(sanitizeSlideNode(root), true));
}
