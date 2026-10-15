// Presentation-only SVG viewports. Native controls own zoom commands; no source or provider authority lives here.
(function () {
  "use strict";
  const viewports = new Map();
  const dirty = new Set();
  let generation = "";
  let frame = null;
  // Limits come from protocol.json, supplied as window.peerSpecProtocol (see host-bridge.js).
  const { maximumDiagramScale: maximumScale, minimumDiagramScale: minimumScale,
    maximumDiagramViewports } = window.peerSpecProtocol.limits;
  // Largest scale step one wheel event makes: a pinch moves in small steps, a Ctrl+wheel notch as the zoom buttons.
  const wheelZoomStep = 1.2;

  // One wheel gesture is a run of events without a pause and with the same modifier. Like the engine's own
  // scroll latching, the whole gesture stays with whatever its first event chose: a document scroll that carries
  // a zoomed diagram under the pointer keeps scrolling the document, and a pan that reaches the diagram's edge
  // does not spill into the document. A gesture that starts on a diagram that cannot take it scrolls the document.
  const wheelGesturePause = 200;
  const wheelGesture = { owner: null, pinch: false, last: -Infinity };
  const viewportEntries = new WeakMap();
  // Passive: it only notes gestures, so scrolling outside diagrams never waits for this frame's script.
  window.addEventListener("wheel", event => {
    const pinch = isPinch(event);
    if (event.timeStamp - wheelGesture.last > wheelGesturePause || pinch !== wheelGesture.pinch) {
      const element = event.target instanceof Element ? event.target.closest(".diagram-viewport") : null;
      const entry = element === null ? undefined : viewportEntries.get(element);
      wheelGesture.owner = entry?.takesWheel(event) ? entry : null;
      wheelGesture.pinch = pinch;
    }
    wheelGesture.last = event.timeStamp;
  }, { capture: true, passive: true });

  // A touchpad pinch arrives as a wheel event with Ctrl set; Ctrl or Cmd with a mouse wheel zooms the same way.
  function isPinch(event) {
    return event.ctrlKey || event.metaKey;
  }

  function wheelPixels(event, page) {
    return event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 16 : event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? page : 1;
  }

  // Offsets on the device pixel grid keep the diagram's lines and text from blurring between pixels.
  function devicePixel(value) {
    const ratio = window.devicePixelRatio || 1;
    return Math.round(value * ratio) / ratio;
  }

  function schedule(viewport) {
    if (viewport) dirty.add(viewport);
    if (frame !== null) return;
    frame = requestAnimationFrame(() => {
      frame = null;
      for (const entry of dirty) {
        if (entry.container.isConnected) entry.paint();
      }
      dirty.clear();
      report();
    });
  }

  function report() {
    const visible = [], offscreen = [];
    for (const entry of viewports.values()) {
      if (!entry.container.isConnected) continue;
      const rect = entry.viewport.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) continue;
      const target = rect.bottom > 0 && rect.top < window.innerHeight
        && rect.right > 0 && rect.left < window.innerWidth ? visible : offscreen;
      target.push({ id: entry.id, x: rect.x, y: rect.y, width: rect.width,
        height: rect.height, scale: entry.scale });
    }
    window.peerSpecPostToHost("diagramViewports", { generation, viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight, diagrams: visible.concat(offscreen).slice(0, maximumDiagramViewports) });
  }

  function boundedOffset(offset, available, content) {
    return content <= available ? (available - content) / 2 : Math.min(0, Math.max(available - content, offset));
  }

  // Wraps a diagram's SVG in its clipping viewport and transformed canvas inside `container`.
  function mountViewport(container, svg, id) {
    const viewport = document.createElement("div");
    viewport.className = "diagram-viewport";
    const canvas = document.createElement("div");
    canvas.className = "diagram-canvas";
    canvas.appendChild(svg);
    viewport.appendChild(canvas);
    container.appendChild(viewport);
    container.dataset.peerSpecDiagramId = id;
    return { container, svg, viewport, canvas };
  }

  // Owns one SVG's fit size, focal transform and pointer interaction within a stable clipping rectangle.
  // Zoom lays the SVG out at its zoomed size rather than scaling it with a transform: the engine draws vector
  // content again at that size, where a scaled layer keeps tiles rasterized at an earlier scale and blurs.
  // `mounted` comes from mountViewport; `width` is the viewport's measured width.
  class DiagramViewport {
    constructor(mounted, id, definition, previous, width) {
      this.container = mounted.container;
      this.id = id;
      this.definition = definition;
      this.naturalWidth = mounted.svg.viewBox.baseVal.width;
      this.naturalHeight = mounted.svg.viewBox.baseVal.height;
      this.scale = previous?.definition === definition ? previous.scale : 1;
      this.x = 0;
      this.y = 0;
      this.width = 0;
      this.height = 0;
      this.drag = null;
      this.suppressClick = false;
      this.viewport = mounted.viewport;
      this.canvas = mounted.canvas;
      viewportEntries.set(this.viewport, this);
      this.resize(previous, width);
      this.resizeObserver = new ResizeObserver(() => this.resize());
      this.resizeObserver.observe(this.viewport);
      this.bindPan();
    }

    resize(previous, width = this.viewport.clientWidth) {
      if (width <= 0 || (width === this.width && !previous)) return;
      const height = Math.min(480, Math.max(96, this.naturalHeight * Math.min(1, width / this.naturalWidth)));
      const old = previous?.definition === this.definition ? previous : this;
      const centerX = old.baseWidth ? (old.width / 2 - old.x) / (old.baseWidth * old.scale) : 0.5;
      const centerY = old.baseHeight ? (old.height / 2 - old.y) / (old.baseHeight * old.scale) : 0.5;
      this.width = width;
      this.height = height;
      const fit = Math.min(1, width / this.naturalWidth, height / this.naturalHeight);
      this.baseWidth = this.naturalWidth * fit;
      this.baseHeight = this.naturalHeight * fit;
      this.viewport.style.height = `${height}px`;
      this.sizeCanvas();
      this.x = width / 2 - centerX * this.baseWidth * this.scale;
      this.y = height / 2 - centerY * this.baseHeight * this.scale;
      this.constrain();
      schedule(this);
      window.dispatchEvent(new Event("peer-spec-diagram-resize"));
    }

    constrain() {
      this.x = boundedOffset(this.x, this.width, this.baseWidth * this.scale);
      this.y = boundedOffset(this.y, this.height, this.baseHeight * this.scale);
    }

    zoom(factor, anchorX, anchorY) {
      const next = Math.min(maximumScale, Math.max(minimumScale, this.scale * factor));
      const ratio = next / this.scale;
      const x = this.width * anchorX;
      const y = this.height * anchorY;
      this.x = x - (x - this.x) * ratio;
      this.y = y - (y - this.y) * ratio;
      this.scale = next;
      this.constrain();
      schedule(this);
    }

    reset() {
      this.endDrag();
      this.scale = 1;
      this.x = (this.width - this.baseWidth) / 2;
      this.y = (this.height - this.baseHeight) / 2;
      schedule(this);
    }

    sizeCanvas() {
      this.canvas.style.width = `${this.baseWidth * this.scale}px`;
      this.canvas.style.height = `${this.baseHeight * this.scale}px`;
    }

    paint() {
      this.sizeCanvas();
      this.canvas.style.transform = `translate(${devicePixel(this.x)}px, ${devicePixel(this.y)}px)`;
      this.viewport.classList.toggle("diagram-can-pan", this.scale > 1);
    }

    // Whether a wheel gesture starting with `event` belongs to this diagram: always a pinch, which zooms it,
    // and a scroll only while the zoomed diagram can still pan that way.
    takesWheel(event) {
      if (!this.container.isConnected) return false;
      if (isPinch(event)) return true;
      if (this.scale <= 1) return false;
      const unit = wheelPixels(event, this.height);
      return boundedOffset(this.x - event.deltaX * unit, this.width, this.baseWidth * this.scale) !== this.x
        || boundedOffset(this.y - event.deltaY * unit, this.height, this.baseHeight * this.scale) !== this.y;
    }

    wheel(event) {
      const unit = wheelPixels(event, this.height);
      if (isPinch(event)) {
        const rect = this.viewport.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const factor = Math.min(wheelZoomStep, Math.max(1 / wheelZoomStep, Math.exp(-event.deltaY * unit / 100)));
        const anchor = (offset, length) => Math.min(1, Math.max(0, offset / length));
        this.zoom(factor, anchor(event.clientX - rect.left, rect.width), anchor(event.clientY - rect.top, rect.height));
        return;
      }
      this.x -= event.deltaX * unit;
      this.y -= event.deltaY * unit;
      this.constrain();
      schedule(this);
    }

    bindPan() {
      this.viewport.addEventListener("wheel", event => {
        if (wheelGesture.owner !== this) return;
        event.preventDefault();
        this.wheel(event);
      }, { passive: false });
      this.viewport.addEventListener("pointerdown", event => {
        if (event.button !== 0 || this.scale <= 1) return;
        // Labels keep native text selection; dragging the remaining diagram surface pans it.
        if (event.target instanceof Element && event.target.closest("text, tspan")) return;
        event.preventDefault();
        this.endDrag();
        this.suppressClick = false;
        this.drag = { id: event.pointerId, x: event.clientX, y: event.clientY,
          originX: event.clientX, originY: event.clientY, moved: false };
        this.viewport.setPointerCapture(event.pointerId);
        this.viewport.classList.add("diagram-panning");
        // Listen outside the viewport too: native controls and focus changes can interrupt capture.
        this.dragEvents = new AbortController();
        const options = { capture: true, signal: this.dragEvents.signal };
        const endPointer = event => {
          if (this.drag?.id === event.pointerId) this.endDrag();
        };
        window.addEventListener("pointerup", endPointer, options);
        window.addEventListener("pointercancel", endPointer, options);
        window.addEventListener("pointerdown", () => this.endDrag(), options);
        window.addEventListener("blur", () => this.endDrag(), options);
        window.addEventListener("keydown", event => {
          if (event.key === "Escape") this.endDrag();
        }, options);
        document.addEventListener("visibilitychange", () => {
          if (document.hidden) this.endDrag();
        }, options);
      });
      this.viewport.addEventListener("pointermove", event => {
        if (!this.drag || this.drag.id !== event.pointerId) return;
        if ((event.buttons & 1) === 0) {
          this.endDrag();
          return;
        }
        const dx = event.clientX - this.drag.x, dy = event.clientY - this.drag.y;
        this.drag.moved ||= Math.hypot(event.clientX - this.drag.originX, event.clientY - this.drag.originY) > 2;
        this.drag.x = event.clientX;
        this.drag.y = event.clientY;
        this.x += dx;
        this.y += dy;
        this.constrain();
        schedule(this);
      });
      this.viewport.addEventListener("lostpointercapture", event => {
        if (this.drag?.id === event.pointerId) this.endDrag();
      });
      this.viewport.addEventListener("dragstart", event => event.preventDefault());
      this.viewport.addEventListener("click", event => {
        if (!this.suppressClick) return;
        this.suppressClick = false;
        event.preventDefault();
        event.stopPropagation();
      }, true);
    }

    // Clear ownership before releasing capture, which can synchronously deliver cancellation.
    endDrag() {
      if (!this.drag) return;
      const { id, moved } = this.drag;
      this.drag = null;
      this.suppressClick = moved;
      this.dragEvents?.abort();
      this.dragEvents = null;
      this.viewport.classList.remove("diagram-panning");
      if (this.viewport.hasPointerCapture(id)) this.viewport.releasePointerCapture(id);
    }

    release() {
      this.endDrag();
      this.resizeObserver.disconnect();
      if (wheelGesture.owner === this) wheelGesture.owner = null;
    }
  }

  // Only packaged rendering code installs identities; source markup cannot add an actionable viewport.
  window.peerSpecDiagramViewports = {
    beginGeneration(value) {
      if (generation === String(value)) return;
      for (const entry of viewports.values()) entry.release();
      viewports.clear();
      dirty.clear();
      generation = String(value);
      schedule();
    },
    install(container, id, definition, value) {
      return this.installAll([{ container, diagramID: id, definition }], value)[0];
    },
    // Installs several viewports and says, for each, whether it was installed. Their widths are measured
    // together, after every viewport is in the document: one layout for all of them, not one per diagram.
    installAll(entries, value) {
      const mounted = entries.map(({ container, diagramID: id }) => {
        if (String(value) !== generation) return null;
        const svg = container.querySelector("svg");
        const bounds = svg?.viewBox?.baseVal;
        if (!bounds || !Number.isFinite(bounds.width) || !Number.isFinite(bounds.height)
          || bounds.width <= 0 || bounds.height <= 0) return null;
        const previous = viewports.get(id);
        previous?.release();
        return { previous, elements: mountViewport(container, svg, id) };
      });
      const widths = mounted.map(entry => entry?.elements.viewport.clientWidth);
      mounted.forEach((entry, index) => {
        if (entry === null) return;
        const { diagramID: id, definition } = entries[index];
        viewports.set(id, new DiagramViewport(entry.elements, id, definition, entry.previous, widths[index]));
      });
      return mounted.map(entry => entry !== null);
    },
    pruneDetached() {
      for (const [id, entry] of viewports) {
        if (entry.container.isConnected) continue;
        entry.release();
        dirty.delete(entry);
        viewports.delete(id);
      }
      schedule();
    },
    geometryChanged: () => schedule()
  };

  window.peerSpecZoomDiagram = function (id, factor, anchorX, anchorY, value) {
    const entry = viewports.get(id);
    if (String(value) !== generation || !entry?.container.isConnected
      || !Number.isFinite(factor) || factor <= 0 || factor > 64
      || !Number.isFinite(anchorX) || !Number.isFinite(anchorY)
      || anchorX < 0 || anchorX > 1 || anchorY < 0 || anchorY > 1) return false;
    entry.zoom(factor, anchorX, anchorY);
    return true;
  };
  window.peerSpecResetDiagram = function (id, value) {
    const entry = viewports.get(id);
    if (String(value) !== generation || !entry?.container.isConnected) return false;
    entry.reset();
    return true;
  };
}());
