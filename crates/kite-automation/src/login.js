// Kite's login watch. Runs in an isolated world: page scripts can't see these variables or the binding.
// Tells Kite when the page shows a password field (kiteLogin('{"kind":"form","present":true}')) and, when the user
// sends a login form, what was in it ('{"kind":"submit","username":..,"password":..}') so Kite can offer to save it.
(() => {
  if (window.__kiteLogin) return;
  window.__kiteLogin = true;
  const send = o => kiteLogin(JSON.stringify(o));
  const visible = e => e.isConnected && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden';
  const passwords = root => Array.from(root.querySelectorAll('input[type=password]')).filter(visible);
  // The username field: the last visible text-like input before the password field, in its form (or the page).
  const userFor = p => {
    let best = null;
    for (const e of (p.form || document).querySelectorAll('input')) {
      if (!['text', 'email', 'tel', ''].includes(e.type) || !visible(e)) continue;
      if (e.compareDocumentPosition(p) & Node.DOCUMENT_POSITION_FOLLOWING) best = e;
    }
    return best;
  };
  let had = null;
  const check = () => {
    const has = passwords(document).length > 0;
    if (has !== had) {
      had = has;
      send({ kind: 'form', present: has });
    }
  };
  let timer = 0;
  new MutationObserver(() => {
    clearTimeout(timer);
    timer = setTimeout(check, 300);
  }).observe(document, { subtree: true, childList: true, attributes: true, attributeFilter: ['type', 'style', 'class', 'hidden'] });
  check();
  const capture = p => {
    if (!p || !p.value) return;
    const u = userFor(p);
    send({ kind: 'submit', origin: location.origin, username: u ? u.value : '', password: p.value });
  };
  const filled = root => passwords(root).find(p => p.value);
  // Only what a person does: trusted events.
  document.addEventListener('submit', e => {
    if (e.isTrusted) capture(filled(e.target));
  }, true);
  document.addEventListener('keydown', e => {
    if (e.isTrusted && e.key === 'Enter' && e.target && e.target.type === 'password') capture(e.target);
  }, true);
  document.addEventListener('click', e => {
    if (!e.isTrusted || !e.target.closest) return;
    const b = e.target.closest('button, input[type=submit], [role=button]');
    if (!b) return;
    const submit = b.type === 'submit' || /log ?in|sign ?in|continue|next|submit|masuk/i.test(b.textContent || b.value || '');
    if (submit) capture(filled(b.form || document));
  }, true);
})()
