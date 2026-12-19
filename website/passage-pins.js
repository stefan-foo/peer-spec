// Connect the inline marker after a quoted passage to the open discussion.
(() => {
  const entries = new Map();
  let layer;
  let tether;
  let openThread = null;
  let frame = 0;
  let observedDialog = null;
  let resizeObserver = null;
  const narrow = window.matchMedia("(max-width: 32rem)");

  function node(tag, className) {
    const element = document.createElement(tag);
    if (className) element.className = className;
    return element;
  }

  function icon() {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");
    const bubble = document.createElementNS("http://www.w3.org/2000/svg", "path");
    bubble.setAttribute("d", "M4 2.75h8a1.75 1.75 0 0 1 1.75 1.75v5A1.75 1.75 0 0 1 12 11.25H7l-3.25 2v-2H4A1.75 1.75 0 0 1 2.25 9.5v-5A1.75 1.75 0 0 1 4 2.75z");
    svg.append(bubble);
    return svg;
  }

  function ensureLayer() {
    if (!layer?.isConnected) {
      layer = node("div");
      layer.id = "passage-pin-layer";
      layer.setAttribute("aria-label", "Passage discussions");
      document.body.append(layer);
    }
    if (!tether?.isConnected) {
      tether = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      tether.id = "passage-tether";
      tether.setAttribute("aria-hidden", "true");
      tether.setAttribute("focusable", "false");
      tether.innerHTML = `
        <defs>
          <linearGradient id="passage-tether-gradient" gradientUnits="userSpaceOnUse" y1="0" y2="0">
            <stop offset="0" stop-opacity=".32"></stop>
            <stop offset=".12" stop-opacity=".17"></stop>
            <stop offset=".55" stop-opacity=".05"></stop>
            <stop offset="1" stop-opacity=".1"></stop>
          </linearGradient>
          <mask id="passage-tether-clearance" maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height="100%">
            <rect x="0" y="0" width="100%" height="100%" fill="white"></rect>
            <circle class="passage-tether-clearance" r="0" fill="black"></circle>
          </mask>
        </defs>
        <g class="passage-tether-ribbon" mask="url(#passage-tether-clearance)">
          <path class="passage-tether-band" fill="url(#passage-tether-gradient)"></path>
          <path class="passage-tether-upper" fill="none"></path>
          <path class="passage-tether-lower" fill="none"></path>
        </g>`;
      document.body.insertBefore(tether, layer);
    }
  }

  function labelFor(entry) {
    const quote = entry.quote.replace(/\s+/g, " ").trim();
    return `Open discussion: ${quote.length > 96 ? quote.slice(0, 93) + "…" : quote}`;
  }

  function createButton(entry) {
    const button = node("button", "passage-pin");
    button.type = "button";
    button.dataset.passagePin = "";
    button.append(icon());
    button.addEventListener("pointerdown", event => {
      // passage-tools listens on document while starting a text drag. A pin is an
      // interactive source marker, not a passage target.
      event.preventDefault();
      event.stopPropagation();
    }, true);
    button.addEventListener("click", event => {
      event.preventDefault();
      event.stopPropagation();
      entry.onOpen?.();
    });
    return button;
  }

  function reservePinSpace(range) {
    const slot = node("span", "passage-pin-slot");
    slot.setAttribute("aria-hidden", "true");
    // A textless inline slot lets lines wrap around the pin without changing the
    // quoted characters or nesting a focusable button inside the author's links.
    const end = range.cloneRange();
    end.collapse(false);
    end.insertNode(slot);
    return slot;
  }

  function panelRect() {
    const dialog = document.querySelector("#passage-drawer[open]");
    if (!dialog) return null;
    const drawer = dialog.dataset.passagePresentation === "drawer";
    const panel = drawer ? dialog.querySelector(".passage-drawer-surface") : dialog;
    return {
      rect: panel.getBoundingClientRect(),
      quote: drawer && dialog.dataset.passageView === "thread" ? dialog.querySelector(".passage-anchor") : null,
      moving: drawer && panel.getAnimations().some(animation => animation.transitionProperty === "translate"),
    };
  }

  function visible(rect) {
    return Boolean(rect && rect.width > 0 && rect.height > 0 &&
      rect.right > 0 && rect.left < window.innerWidth && rect.bottom > 0 && rect.top < window.innerHeight);
  }

  function positionPins(panel) {
    // A pin's position must not invalidate layout before measuring the next slot.
    const positions = Array.from(entries.values(), entry => ({ entry, rect: entry.slot.getBoundingClientRect() }));
    for (const { entry, rect } of positions) {
      const covered = panel && rect.right > panel.left && rect.left < panel.right &&
        rect.bottom > panel.top && rect.top < panel.bottom;
      const hidden = !visible(rect) || Boolean(covered);
      if (entry.button.hidden !== hidden) entry.button.hidden = hidden;
      if (hidden) continue;
      entry.button.style.left = `${rect.left}px`;
      entry.button.style.top = `${rect.top}px`;
      entry.button.classList.toggle("passage-pin-open", entry.thread === openThread);
    }
  }

  function ribbonGeometry(pinRect, quoteRect, panelRect) {
    const quoteTop = Math.max(quoteRect.top, panelRect.top);
    const quoteBottom = Math.min(quoteRect.bottom, panelRect.bottom);
    if (quoteBottom - quoteTop < 1) return null;
    const x1 = pinRect.right - 3;
    const x2 = quoteRect.left - 2;
    const reach = x2 - x1;
    if (reach <= 0) return null;
    const top = Math.max(pinRect.top + 1, 0);
    const bottom = Math.min(pinRect.bottom - 1, window.innerHeight);
    const control = reach / 2;
    const upper = `M${x1},${top} C${x1 + control},${top} ${x2 - control},${quoteTop} ${x2},${quoteTop}`;
    const lower = `M${x1},${bottom} C${x1 + control},${bottom} ${x2 - control},${quoteBottom} ${x2},${quoteBottom}`;
    return {
      band: `${upper} L${x2},${quoteBottom} C${x2 - control},${quoteBottom} ${x1 + control},${bottom} ${x1},${bottom} Z`,
      upper,
      lower,
      x1,
      x2,
      clearance: { x: (pinRect.left + pinRect.right) / 2, y: (pinRect.top + pinRect.bottom) / 2, radius: (pinRect.right - pinRect.left) / 2 + 3.5 },
    };
  }

  function drawTether(panel) {
    if (!tether) return;
    const entry = openThread && entries.get(openThread);
    let ribbon = null;
    if (entry && !entry.button.hidden && panel?.quote && !narrow.matches) {
      const pinRect = entry.button.getBoundingClientRect();
      const quoteRect = panel.quote.getBoundingClientRect();
      if (visible(pinRect) && visible(quoteRect) && pinRect.right < panel.rect.left && quoteRect.left > pinRect.right) {
        ribbon = ribbonGeometry(pinRect, quoteRect, panel.rect);
      }
    }
    if (!ribbon) {
      tether.removeAttribute("data-shown");
      return;
    }
    tether.querySelector(".passage-tether-band").setAttribute("d", ribbon.band);
    tether.querySelector(".passage-tether-upper").setAttribute("d", ribbon.upper);
    tether.querySelector(".passage-tether-lower").setAttribute("d", ribbon.lower);
    const gradient = tether.querySelector("#passage-tether-gradient");
    gradient.setAttribute("x1", String(ribbon.x1));
    gradient.setAttribute("x2", String(ribbon.x2));
    const clearance = tether.querySelector(".passage-tether-clearance");
    clearance.setAttribute("cx", String(ribbon.clearance.x));
    clearance.setAttribute("cy", String(ribbon.clearance.y));
    clearance.setAttribute("r", String(ribbon.clearance.radius));
    tether.setAttribute("data-shown", "true");
  }

  function draw() {
    frame = 0;
    const panel = panelRect();
    positionPins(panel?.rect);
    drawTether(panel);
    if (panel?.moving) scheduleDraw();
  }

  function scheduleDraw() {
    if (frame || !entries.size) return;
    frame = requestAnimationFrame(draw);
  }

  function watchDialog() {
    const dialog = document.querySelector("#passage-drawer");
    if (dialog === observedDialog) return;
    resizeObserver?.disconnect();
    observedDialog = dialog;
    if (dialog && "ResizeObserver" in window) {
      resizeObserver = new ResizeObserver(scheduleDraw);
      resizeObserver.observe(dialog);
      const quote = dialog.querySelector(".passage-anchor");
      if (quote) resizeObserver.observe(quote);
    }
  }

  function register({ thread, range, quote, onOpen }) {
    if (!thread || !range || typeof onOpen !== "function" || !quote?.trim()) return false;
    ensureLayer();
    let entry = entries.get(thread);
    if (!entry) {
      entry = { thread, quote, onOpen, slot: reservePinSpace(range), button: null };
      entry.button = createButton(entry);
      entries.set(thread, entry);
      layer.append(entry.button);
    } else {
      Object.assign(entry, { quote, onOpen });
    }
    entry.button.setAttribute("aria-label", labelFor(entry));
    entry.button.title = labelFor(entry);
    entry.button.setAttribute("aria-current", thread === openThread ? "true" : "false");
    watchDialog();
    scheduleDraw();
    return true;
  }

  function unregister(thread) {
    const entry = entries.get(thread);
    if (!entry) return;
    entry.button.remove();
    entry.slot.remove();
    entries.delete(thread);
    if (openThread === thread) setOpen(null);
    scheduleDraw();
  }

  function setOpen(thread) {
    openThread = thread || null;
    if (!openThread) tether?.removeAttribute("data-shown");
    for (const entry of entries.values()) entry.button.setAttribute("aria-current", entry.thread === openThread ? "true" : "false");
    watchDialog();
    ensureLayer();
    scheduleDraw();
  }

  window.addEventListener("resize", scheduleDraw);
  window.visualViewport?.addEventListener("resize", scheduleDraw);
  window.visualViewport?.addEventListener("scroll", scheduleDraw);
  document.addEventListener("scroll", scheduleDraw, true);
  document.addEventListener("pointerdown", event => {
    if (event.target instanceof Element && event.target.closest("[data-passage-pin]")) {
      event.preventDefault();
      event.stopPropagation();
    }
  }, true);
  if ("ResizeObserver" in window) {
    const bodyObserver = new ResizeObserver(() => { watchDialog(); scheduleDraw(); });
    bodyObserver.observe(document.body);
  }

  window.PeerSpecPassagePins = { register, unregister, setOpen, refresh: scheduleDraw };
})();
