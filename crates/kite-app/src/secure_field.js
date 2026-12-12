// Executed only in a fresh isolated main-frame world. Keep a handle to this
// closure, never a selector. No secret in source code, logs or return values.
(() => {
  "use strict";
  const field = document.activeElement;
  if (window.top !== window || window.opener || !window.isSecureContext ||
      !(field instanceof HTMLInputElement)) return null;
  const doc = document, href = location.href, form = field.form;
  const identity = () => JSON.stringify([
    field.id, field.name, field.type, field.autocomplete, field.placeholder,
    field.maxLength, field.getAttribute("aria-label"), field.getAttribute("formaction"),
    form?.action, form?.method, form?.target
  ]);
  const signature = identity();
  const account = form?.querySelector('input[autocomplete="username"],input[type="email"]');
  const username = account?.value;
  let used = false;
  const deadline = performance.now() + 120_000;
  const signal = AbortSignal.timeout(120_000);
  // Blurring the window for a native sheet is fine. Moving to a different
  // field and back within the same document is not.
  doc.addEventListener("focusin", e => {
    if (e.target !== field) used = true;
  }, {capture:true, signal});
  function safe(kind, url, origin) {
    if (used || performance.now() >= deadline || doc !== document || location.href !== href || href !== url ||
        location.origin !== origin || location.protocol !== "https:" || window.opener ||
        document.visibilityState !== "visible" || document.activeElement !== field ||
        !field.isConnected || field.ownerDocument !== doc || field.form !== form ||
        signature !== identity() || field.value || field.readOnly ||
        field.matches(":disabled") || field.closest('[hidden],[inert],[aria-hidden="true"]') ||
        !field.checkVisibility({checkOpacity:true, checkVisibilityCSS:true})) return false;
    if (form && (new URL(form.action).origin !== origin ||
        !["", "_self"].includes(form.target) ||
        account !== form.querySelector('input[autocomplete="username"],input[type="email"]') ||
        username !== account?.value)) return false;
    if (field.hasAttribute("formaction")) return false;
    const rect = field.getBoundingClientRect();
    if (rect.width < 8 || rect.height < 8 ||
        document.elementFromPoint(rect.x + rect.width/2, rect.y + rect.height/2) !== field) return false;
    const api = [field.name, field.id].some(s => /^(api[-_]?key|api[-_]?token)$/i.test(s));
    if (kind === "otp") return ["text", "tel", "password"].includes(field.type) &&
      field.autocomplete === "one-time-code" && !api;
    if (kind === "api") return api && ["text", "password"].includes(field.type) &&
      ["", "off"].includes(field.autocomplete);
    return kind === "password" && !api && field.type === "password" &&
      ["", "off", "current-password"].includes(field.autocomplete);
  }
  return (kind, url, origin, value, until) => {
    try {
      if (!safe(kind, url, origin)) return false;
      if (value === null) return true; // Non-mutating preflight.
      used = true;
      if (!Number.isSafeInteger(until) || Date.now() >= until ||
          typeof value !== "string" || !value || /[\r\n\0]/.test(value) ||
          (field.maxLength >= 0 && value.length > field.maxLength)) return false;
      // One synchronous turn. Never synthesize keys, call submit or change focus.
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(field, value);
      field.dispatchEvent(new Event("input", {bubbles:true}));
      return true;
    } catch (_) { return false; }
  };
})()
