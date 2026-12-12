// Run on the resolved element in Kite's isolated main-frame world. Never let a
// page's replacement for elementFromPoint or getClientRects choose the click.
function (point) {
    if (!this.isConnected || this.ownerDocument !== document ||
        !this.checkVisibility({checkOpacity: true, checkVisibilityCSS: true})) return null;

    // Test the innermost tree first (including closed shadow roots), then each
    // host in its parent tree so an overlay outside a component also blocks it.
    const hits = (x, y) => {
        let el = this;
        while (el) {
            if (el.closest(':disabled,[inert],[aria-disabled="true" i]')) return false;
            const root = el.getRootNode();
            const hit = root.elementFromPoint(x, y);
            if (!hit || !el.contains(hit)) return false;
            // An icon/text child is fine. A different button, link, etc. inside
            // a container is not the action the user saw on the approval card.
            for (let child = hit; child !== el; child = child.parentElement) {
                if (child.matches('a[href],button,input,textarea,select,iframe,[role=button],[role=link],[inert]')) return false;
            }
            el = root.host;
        }
        return true;
    };
    if (point) return hits(...point) ? point : null;
    // Wrapped links can have disjoint rects. Sample the visible part of each;
    // a sticky header may obscure its center while leaving an edge clickable.
    const rects = this.getClientRects();
    for (let i = 0; i < Math.min(rects.length, 16); i++) {
        const r = rects[i];
        const left = Math.max(0, r.left), top = Math.max(0, r.top);
        const w = Math.min(innerWidth, r.right) - left, h = Math.min(innerHeight, r.bottom) - top;
        if (w <= 0 || h <= 0) continue;
        for (const [u, v] of [[.5, .5], [.2, .2], [.8, .8], [.2, .8], [.8, .2]]) {
            const x = left + w * u, y = top + h * v;
            if (hits(x, y)) return [x, y];
        }
    }
    return null;
}
