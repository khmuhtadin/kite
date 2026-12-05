// Kite's selection popup. Runs in an isolated world: page scripts can't see these variables or the binding.
// Selecting text shows Summarize and Translate next to it (a closed shadow root, so page CSS and scripts can't
// reach the buttons); a real click calls kiteSelection('{"kind":..,"text":..}').
(() => {
  if (window.__kiteSelection) return;
  window.__kiteSelection = true;
  let box = null;
  const hide = () => {
    if (box) box.remove();
    box = null;
  };
  const show = () => {
    const sel = getSelection();
    const text = String(sel).trim();
    if (text.length < 2 || sel.rangeCount === 0) return;
    const r = sel.getRangeAt(0).getBoundingClientRect();
    if (r.width === 0 && r.height === 0) return;
    box = document.createElement('div');
    const root = box.attachShadow({ mode: 'closed' });
    root.innerHTML = `<style>
      div { display: flex; gap: 2px; padding: 3px; border-radius: 9px; background: #1d1d20; box-shadow: 0 4px 16px rgba(0,0,0,.28), 0 0 0 1px rgba(255,255,255,.08);
        font: 500 12px -apple-system, system-ui, sans-serif; animation: in 120ms ease-out; }
      button { all: unset; cursor: default; color: #f2f2f3; padding: 5px 9px; border-radius: 6px; }
      button:hover { background: rgba(255,255,255,.12); }
      @keyframes in { from { opacity: 0; transform: translateY(3px); } }
      @media (prefers-reduced-motion: reduce) { div { animation: none; } }
    </style><div><button data-kind="summarize">Summarize</button><button data-kind="translate">Translate</button></div>`;
    for (const b of root.querySelectorAll('button')) {
      b.addEventListener('mousedown', (e) => e.preventDefault()); // keep the selection
      b.addEventListener('click', (e) => {
        if (!e.isTrusted) return;
        hide();
        kiteSelection(JSON.stringify({ kind: b.dataset.kind, text }));
      });
    }
    const top = r.top > 44 ? r.top - 38 : r.bottom + 8;
    const left = Math.max(8, Math.min(r.left, innerWidth - 190));
    box.style.cssText = `all: initial; position: fixed; z-index: 2147483647; top: ${top}px; left: ${left}px;`;
    document.documentElement.appendChild(box);
  };
  document.addEventListener('mousedown', (e) => {
    if (box && e.target !== box) hide();
  }, true);
  document.addEventListener('mouseup', (e) => {
    if (e.target === box) return;
    setTimeout(() => {
      hide();
      show();
    }, 0);
  }, true);
  addEventListener('scroll', hide, true);
  document.addEventListener('keydown', hide, true);
})();
