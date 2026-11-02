(function (protocol) {
  // The design probe (SPEC-024 design §6). The desktop host serves this function expression,
  // called with the design protocol (`renderer/design/protocol.json`), as the first script of a
  // design's served copy, so it runs before the design's own scripts and keeps what it needs in
  // this closure as it was at start (postMessage, getComputedStyle, addEventListener and the DOM
  // methods it measures with). It is served only to views whose project is trusted (D24).
  //
  // It reports view state only: `ready` (the document's size and whether its fonts loaded),
  // `blocked` (loads the frame's policy refused), `key` (Esc, F6, F11, Ctrl/Cmd shortcuts the
  // frame does not keep, and tool keys while a tool is active), `link` (a link it kept from
  // navigating the frame) and, with Select, `hover`, `pick` and `clear`; `boxes` follow the places
  // the host set; `scroll` follows the document's scroll position once the host sent `scrollTo`
  // (rendered review); `stepBoxes` follow the start elements of a canvas screen's steps the host set
  // with `setSteps`; with Play, a click on one of those start elements (or inside it) posts
  // `stepClicked` (and the design never sees it) and any other click `missed` (the design handles
  // it). The design's own scripts can post the same messages, so the host validates every
  // one in the core (`check_design_message`) and never acts on anything but view state. It takes
  // `setTool`, `setPlaces`, `selectRelative`, `select`, `pickAt`, `measure`, `preview`, `applyTweaks`,
  // `revertPreviews`, `scrollTo` and `setSteps` from its parent window only, checked against the protocol's limits. With the
  // inert tool, `pickAt` names a point the person pointed at on the host's layer, answered with a pick of the element
  // under it or a clear (SPEC-034 D8). Previews
  // are inline styles shown while a value is being changed; the core writes the file, and the
  // reload that follows replaces them.
  "use strict";

  const host = window.parent;
  // An opaque-origin frame must name the window it posts to; its only parent is the application window.
  const hostOrigin = window.location.ancestorOrigins ? window.location.ancestorOrigins[0] : undefined;
  if (host === window || typeof hostOrigin !== "string" || hostOrigin === "null") return;
  const postToHost = host.postMessage.bind(host);
  const listen = EventTarget.prototype.addEventListener;
  const computedStyle = window.getComputedStyle.bind(window);
  const then = Promise.prototype.then;
  const microtask = window.queueMicrotask.bind(window);
  const nextFrame = window.requestAnimationFrame.bind(window);
  const scrollWindow = window.scrollTo.bind(window);
  const getAttribute = Element.prototype.getAttribute;
  const rectOf = Element.prototype.getBoundingClientRect;
  const matchesSelector = Element.prototype.matches;
  const selectAll = Document.prototype.querySelectorAll;
  const selectOne = Document.prototype.querySelector;
  const elementAt = Document.prototype.elementFromPoint;
  const selectWithin = Element.prototype.querySelectorAll;
  const selectionOf = Document.prototype.getSelection;
  const collapseRanges = Selection.prototype.removeAllRanges;
  const Observer = window.MutationObserver;
  const setStyle = CSSStyleDeclaration.prototype.setProperty;
  const readStyle = CSSStyleDeclaration.prototype.getPropertyValue;
  const readPriority = CSSStyleDeclaration.prototype.getPropertyPriority;
  const removeStyle = CSSStyleDeclaration.prototype.removeProperty;
  const encoder = new TextEncoder();

  const versionKey = protocol.frame.versionKey;
  const version = protocol.protocolVersion;
  const limits = protocol.limits;
  const offsetAttribute = protocol.probe.offsetAttribute;
  const toolKeys = new Set(protocol.keys.tool);
  const impliedTags = new Set(protocol.impliedTags);
  const styleProperties = Object.keys(protocol.records.computedStyles);
  const tools = new Set(protocol.hostMessages.setTool.fields.tool.values);
  const directions = new Set(protocol.hostMessages.selectRelative.fields.direction.values);
  const previewProperties = new Set(protocol.records.stylePreview.property.values);
  const viewID = window.location.pathname.split("/")[1] || "";
  const here = new URL(window.location.href);

  function send(name, payload) {
    postToHost({ [versionKey]: version, kind: "message", name, payload }, hostOrigin);
  }

  /** `text` cut to at most `limit` UTF-8 bytes at a code point, so a surrogate pair is never split. */
  function bounded(text, limit) {
    const value = String(text);
    if (encoder.encode(value).length <= limit) return value;
    let bytes = 0;
    let end = 0;
    for (const character of value) {
      // A lone surrogate is encoded as U+FFFD, three bytes.
      const point = character.codePointAt(0);
      const width = point < 0x80 ? 1 : point < 0x800 ? 2 : point < 0x10000 ? 3 : 4;
      if (bytes + width > limit) break;
      bytes += width;
      end += character.length;
    }
    return value.slice(0, end);
  }

  /** `text` with whitespace collapsed, cut to at most `limit` characters. */
  function excerpt(text, limit) {
    // A large container's text is cut before it is collapsed, so a click stays cheap.
    const start = String(text).slice(0, limit * 64);
    return Array.from(start.replace(/\s+/g, " ").trim()).slice(0, limit).join("");
  }

  function size(value) {
    return Math.min(Math.max(Number(value) || 0, 0), limits.maximumGeometryMagnitude);
  }

  function coordinate(value) {
    const magnitude = limits.maximumGeometryMagnitude;
    return Math.min(Math.max(Number(value) || 0, -magnitude), magnitude);
  }

  function boundsOf(element) {
    const rect = rectOf.call(element);
    return { x: coordinate(rect.x), y: coordinate(rect.y), width: size(rect.width), height: size(rect.height) };
  }

  // Ready: once the document loaded, again when its fonts finish, and when the host measures.
  function reportReady() {
    const root = document.documentElement;
    const body = document.body;
    const fontsReady = !document.fonts || document.fonts.status === "loaded";
    send("ready", {
      viewID,
      width: size(Math.max(root ? root.scrollWidth : 0, body ? body.scrollWidth : 0)),
      height: size(Math.max(root ? root.scrollHeight : 0, body ? body.scrollHeight : 0)),
      fontsReady,
    });
    return fontsReady;
  }
  listen.call(window, "load", () => {
    if (!reportReady()) then.call(document.fonts.ready, reportReady);
  }, { once: true });

  // Blocked: policy violations, sent together once the current task ends.
  const blockedKinds = new Map([
    ["script", "script"], ["style", "style"], ["font", "font"], ["img", "image"], ["media", "media"],
    ["connect", "connection"], ["frame", "frame"], ["child", "frame"], ["form", "form"], ["worker", "worker"],
  ]);
  function blockedKind(directive) {
    const name = directive === "form-action" ? "form" : directive.split("-")[0];
    return blockedKinds.get(name) || "other";
  }
  let pending = [];
  function flushBlocked() {
    const entries = pending;
    pending = [];
    if (entries.length > 0) send("blocked", { entries });
  }
  listen.call(window, "securitypolicyviolation", event => {
    if (pending.length >= limits.maximumBlockedEntries) return;
    const directive = String(event.effectiveDirective || event.violatedDirective || "");
    pending.push({
      kind: blockedKind(directive),
      url: bounded(event.blockedURI || "", limits.maximumUrlBytes),
      directive: bounded(directive, limits.maximumDirectiveBytes),
    });
    if (pending.length === 1) microtask(flushBlocked);
  }, true);

  // Tools: the host sets one; while it holds any, the design's own handlers do not receive the
  // clicks and keys the tool uses (REQ-179.2).
  let tool = "none";
  let places = [];
  let selectedElement = null;

  // Places (design §5, REQ-179.4): an element's place is its own `data-ps-at` when no other
  // element carries the same offset, else its nearest ancestor's.
  /** The parent element, through an open shadow root to its host. */
  function parentOf(element) {
    if (element.parentElement !== null) return element.parentElement;
    const root = element.getRootNode();
    return root instanceof ShadowRoot ? root.host : null;
  }
  // How many elements of the document carry each offset looked up since the document last
  // changed; the document's observer below forgets them on every change.
  const offsetCounts = new Map();
  function offsetCount(value) {
    let count = offsetCounts.get(value);
    if (count === undefined) {
      count = selectAll.call(document, `[${offsetAttribute}="${value}"]`).length;
      offsetCounts.set(value, count);
    }
    return count;
  }
  function offsetOf(element) {
    const value = getAttribute.call(element, offsetAttribute);
    if (value === null || !/^\d+$/.test(value)) return null;
    return offsetCount(value) === 1 ? Number(value) : null;
  }
  /** The place of `element` and why it is there, or null when it is the background or has none. */
  function placeOf(element) {
    const tag = element.localName;
    if (element === document.documentElement || element === document.body) return null;
    for (let candidate = element; candidate !== null; candidate = parentOf(candidate)) {
      const offset = offsetOf(candidate);
      if (offset === null) continue;
      if (candidate === element) return { element: candidate, offset, reason: "own" };
      const implied = impliedTags.has(tag) && getAttribute.call(element, offsetAttribute) === null;
      return { element: candidate, offset, reason: implied ? "browserAdded" : "scriptMade" };
    }
    return null;
  }
  /** The element the pointer is on, inside open shadow roots too. */
  function targetOf(event) {
    const path = event.composedPath();
    for (const node of path) if (node instanceof Element) return node;
    return null;
  }

  function pathOf(element) {
    const steps = [];
    for (let node = element; node !== null; node = parentOf(node)) {
      steps.push({
        tag: bounded(node.localName, limits.maximumTagBytes),
        id: bounded(node.id || "", limits.maximumIdentifierBytes),
        classes: bounded(Array.from(node.classList).join(" "), limits.maximumClassesBytes),
      });
    }
    // Root first; a deeper element keeps its nearest steps, ending with itself.
    return steps.reverse().slice(-limits.maximumPathSteps);
  }

  function stylesOf(element) {
    const computed = computedStyle(element);
    const styles = {};
    for (const property of styleProperties) {
      styles[property] = bounded(computed[property] || "", limits.maximumStyleValueBytes);
    }
    return styles;
  }

  // Accessible role and name from markup (design §6): an approximation, labelled as computed by
  // Peer Spec where it is shown.
  const implicitRoles = {
    article: "article", aside: "complementary", button: "button", dialog: "dialog", footer: "contentinfo",
    form: "form", h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading",
    header: "banner", hr: "separator", img: "img", li: "listitem", main: "main", nav: "navigation",
    ol: "list", option: "option", p: "paragraph", progress: "progressbar", section: "region",
    select: "combobox", table: "table", tbody: "rowgroup", td: "cell", textarea: "textbox",
    th: "columnheader", thead: "rowgroup", tr: "row", ul: "list",
  };
  const inputRoles = {
    button: "button", checkbox: "checkbox", email: "textbox", image: "button", number: "spinbutton",
    radio: "radio", range: "slider", reset: "button", search: "searchbox", submit: "button",
    tel: "textbox", text: "textbox", url: "textbox",
  };
  function roleOf(element) {
    const explicit = (getAttribute.call(element, "role") || "").trim().toLowerCase().split(/\s+/)[0];
    let role = explicit;
    if (!role) {
      const tag = element.localName;
      if (tag === "a" || tag === "area") role = element.hasAttribute("href") ? "link" : "";
      else if (tag === "input") role = inputRoles[(element.type || "text").toLowerCase()] || "textbox";
      else role = implicitRoles[tag] || "";
    }
    return /^[a-z-]*$/.test(role) ? bounded(role, limits.maximumRoleBytes) : "";
  }
  function nameOf(element) {
    const limit = limits.maximumExcerptCharacters;
    const labelledBy = getAttribute.call(element, "aria-labelledby");
    if (labelledBy) {
      const text = labelledBy.trim().split(/\s+/)
        .map(id => document.getElementById(id))
        .filter(label => label !== null)
        .map(label => label.textContent || "")
        .join(" ");
      if (text.trim()) return excerpt(text, limit);
    }
    for (const attribute of ["aria-label", "alt"]) {
      const value = getAttribute.call(element, attribute);
      if (value && value.trim()) return excerpt(value, limit);
    }
    if (element.labels && element.labels.length > 0) {
      const text = Array.from(element.labels, label => label.textContent || "").join(" ");
      if (text.trim()) return excerpt(text, limit);
    }
    const title = getAttribute.call(element, "title");
    if (title && title.trim()) return excerpt(title, limit);
    return excerpt(element.textContent || "", limit);
  }

  // Hover: one report per frame while the pointer moves, only when the place or its box changed.
  let pointer = null;
  let hoverScheduled = false;
  let hovered = { offset: null, key: JSON.stringify([null, null]) };
  function reportHover() {
    hoverScheduled = false;
    const place = tool === "select" && pointer !== null ? placeOf(pointer) : null;
    const offset = place === null ? null : place.offset;
    const bounds = place === null ? null : boundsOf(place.element);
    const key = JSON.stringify([offset, bounds]);
    if (key === hovered.key) return;
    hovered = { offset, key };
    send("hover", { offset, bounds });
  }
  function scheduleHover() {
    if (hoverScheduled) return;
    hoverScheduled = true;
    nextFrame(reportHover);
  }

  // Boxes: the places the host set, after a resize, scroll or change of the document.
  let boxesScheduled = false;
  function reportBoxes() {
    boxesScheduled = false;
    if (places.length === 0) return;
    send("boxes", {
      places: places.map(offset => {
        const element = selectAll.call(document, `[${offsetAttribute}="${offset}"]`)[0];
        if (element === undefined) return { offset, bounds: null, visible: false, styles: null };
        return { offset, bounds: boundsOf(element), visible: shown(element), styles: stylesOf(element) };
      }),
    });
  }
  /** Whether `element` takes up space on screen and is not hidden, so a person can click it. */
  function shown(element) {
    const bounds = boundsOf(element);
    const style = computedStyle(element);
    return bounds.width > 0 && bounds.height > 0 && style.visibility !== "hidden" && style.display !== "none";
  }
  // Step boxes (canvas, REQ-232.1): where the element each step starts from is, by step; null when
  // its selector matches nothing, is not a selector, or names an element without a visible size
  // (Play then offers the step as a button).
  let steps = [];
  let stepBoxesScheduled = false;
  function reportStepBoxes() {
    stepBoxesScheduled = false;
    if (steps.length === 0) return;
    send("stepBoxes", {
      steps: steps.map(({ step, selector }) => {
        let element = null;
        try {
          element = selectOne.call(document, selector);
        } catch {
          element = null;
        }
        return { step, bounds: element === null || !shown(element) ? null : boundsOf(element) };
      }),
    });
  }
  function scheduleLayoutReports() {
    if (hovered.offset !== null) scheduleHover();
    if (!stepBoxesScheduled && steps.length > 0) {
      stepBoxesScheduled = true;
      nextFrame(reportStepBoxes);
    }
    if (boxesScheduled || places.length === 0) return;
    boxesScheduled = true;
    nextFrame(reportBoxes);
  }
  listen.call(window, "resize", scheduleLayoutReports);
  // Scroll events of inner scrollers do not bubble but pass the window while capturing.
  listen.call(window, "scroll", scheduleLayoutReports, { capture: true, passive: true });

  // Scroll (rendered review, REQ-186.1): the document's position, once the host asked for it with
  // `scrollTo`, at most once per frame. The position a `scrollTo` set is not reported back, so two
  // sides that follow each other do not echo.
  let scrollFollowed = false;
  let scrollReported = null;
  let scrollScheduled = false;
  function scrollPosition() {
    return { x: coordinate(window.scrollX), y: coordinate(window.scrollY) };
  }
  function reportScroll() {
    scrollScheduled = false;
    const position = scrollPosition();
    if (scrollReported !== null && position.x === scrollReported.x && position.y === scrollReported.y) return;
    scrollReported = position;
    send("scroll", position);
  }
  listen.call(window, "scroll", event => {
    if (!scrollFollowed || scrollScheduled || (event.target !== document && event.target !== window)) return;
    scrollScheduled = true;
    nextFrame(reportScroll);
  }, { passive: true });
  new Observer(() => {
    offsetCounts.clear();
    scheduleLayoutReports();
  }).observe(document, {
    subtree: true, childList: true, attributes: true, characterData: true,
  });

  // Pointer: with Select the probe takes the clicks before the design's handlers (it listens
  // first, on the window while capturing) and reports what they select; with Play it takes only
  // the clicks on a step's start element (or inside it), so the design's own tabs, toggles and
  // links keep working, and reports the others as misses.
  function takesClicks(event) {
    return tool === "select" || (tool === "play" && clickedStep(event) !== null);
  }
  /** Drops any text selection of this document, which the clicks the probe takes cannot clear themselves. */
  function collapseTextSelection() {
    const selection = selectionOf.call(document);
    if (selection !== null) collapseRanges.call(selection);
  }
  function editingText() {
    const active = document.activeElement;
    if (active === null) return false;
    const tag = active.localName;
    return tag === "input" || tag === "textarea" || tag === "select" || active.isContentEditable;
  }
  listen.call(window, "pointermove", event => {
    if (tool !== "select") return;
    pointer = targetOf(event);
    scheduleHover();
  }, true);
  listen.call(window, "pointerout", event => {
    if (event.relatedTarget !== null) return;
    // The pointer left the document.
    pointer = null;
    if (tool === "select") scheduleHover();
  }, true);
  for (const type of ["pointerdown", "pointerup", "mousedown", "mouseup", "dblclick", "auxclick", "touchstart", "touchend"]) {
    listen.call(window, type, event => {
      if (!takesClicks(event)) return;
      event.stopImmediatePropagation();
      // Keeps focus and text selection where they are; touch keeps its scrolling.
      if (!type.startsWith("touch")) event.preventDefault();
    }, { capture: true, passive: false });
  }
  /** The whole text of an element without child elements, for the text field; null otherwise. */
  function contentOf(element) {
    if (element.firstElementChild !== null) return null;
    const text = String(element.textContent || "");
    return Array.from(text).length > limits.maximumContentCharacters ? null : text;
  }
  function reportPick(target, place, shift, double) {
    selectedElement = place.element;
    send("pick", {
      offset: place.offset,
      reason: place.reason,
      path: pathOf(target),
      text: excerpt(target.textContent || "", limits.maximumExcerptCharacters),
      content: contentOf(target),
      bounds: boundsOf(place.element),
      styles: stylesOf(target),
      role: roleOf(target),
      name: nameOf(target),
      shift,
      double,
    });
  }
  // `[` and `]`: the element with its own place nearest above, or first below, the selected one.
  function relativeOf(element, direction) {
    const own = candidate => {
      const place = placeOf(candidate);
      return place !== null && place.element === candidate ? place : null;
    };
    if (direction === "parent") {
      for (let ancestor = parentOf(element); ancestor !== null; ancestor = parentOf(ancestor)) {
        const place = own(ancestor);
        if (place !== null) return place;
      }
      return null;
    }
    for (const descendant of selectWithin.call(element, `[${offsetAttribute}]`)) {
      const place = own(descendant);
      if (place !== null) return place;
    }
    return null;
  }
  // Play (REQ-233.2): the first step whose start element is the clicked element or holds it.
  function clickedStep(event) {
    for (const node of event.composedPath()) {
      if (!(node instanceof Element)) continue;
      for (const { step, selector } of steps) {
        try {
          if (matchesSelector.call(node, selector)) return step;
        } catch {
          // Not a selector: the step cannot be clicked.
        }
      }
    }
    return null;
  }
  listen.call(window, "click", event => {
    if (tool === "play") {
      const step = clickedStep(event);
      if (step === null) {
        // The design handles the click itself; the host outlines what starts a step.
        send("missed", {});
        return;
      }
      event.stopImmediatePropagation();
      event.preventDefault();
      send("stepClicked", { step });
      return;
    }
    if (!takesClicks(event)) return;
    event.stopImmediatePropagation();
    event.preventDefault();
    // A pick or a clear ends a text selection the person made (or Select all made) in the design.
    collapseTextSelection();
    const target = targetOf(event);
    const place = target === null ? null : placeOf(target);
    if (place === null) {
      selectedElement = null;
      send("clear", { shift: event.shiftKey });
      return;
    }
    // Alt-click climbs through containers even when their children fill their entire box.
    // Repeating it inside the current selection climbs another level each time.
    if (event.altKey) {
      const from = selectedElement !== null && selectedElement.contains(target) ? selectedElement : place.element;
      const parent = relativeOf(from, "parent") || placeOf(from);
      if (parent !== null) {
        reportPick(parent.element, parent, event.shiftKey, false);
        return;
      }
    }
    reportPick(target, place, event.shiftKey, event.detail === 2);
  }, true);

  // Keys: Esc, F6 and F11, Ctrl or Cmd shortcuts except the editing keys the frame keeps (select
  // all, copy, paste, cut, undo, redo), as the renderer's frame forwards them, and the tool keys
  // while a tool is active and no text is being edited in the design.
  const frameEditingKeys = new Set(["a", "c", "v", "x", "y", "z"]);
  function toolKey(event) {
    return tool !== "none" && toolKeys.has(event.key) && !event.ctrlKey && !event.metaKey && !event.altKey
      && !event.shiftKey && !editingText();
  }
  function forwarded(event) {
    const primary = event.ctrlKey || event.metaKey;
    switch (event.key) {
      case "Escape":
      case "F11":
        return !primary && !event.altKey && !event.shiftKey;
      case "F6":
        return !primary && !event.altKey;
      default:
        return primary && !event.getModifierState("AltGraph") && event.key.length === 1
          && (event.shiftKey || event.altKey || !frameEditingKeys.has(event.key.toLowerCase()));
    }
  }
  listen.call(window, "keydown", event => {
    if (event.isComposing) return;
    const isToolKey = toolKey(event);
    if (isToolKey) event.stopImmediatePropagation();
    if (event.defaultPrevented || !(isToolKey || forwarded(event))) return;
    send("key", {
      key: bounded(event.key, limits.maximumKeyBytes),
      code: bounded(event.code, limits.maximumKeyBytes),
      shift: event.shiftKey,
      alt: event.altKey,
      control: event.ctrlKey,
      meta: event.metaKey,
    });
    // The design's own Esc (closing its dialog) keeps working; the app decides what Esc does.
    if (event.key !== "Escape") event.preventDefault();
  }, true);
  for (const type of ["keypress", "keyup"]) {
    listen.call(window, type, event => {
      if (!event.isComposing && toolKey(event)) event.stopImmediatePropagation();
    }, true);
  }

  // Links: a fragment of this design scrolls as in a browser; any other link the design does not
  // handle itself is kept from navigating the frame and reported (REQ-173.6).
  function linkTarget(anchor) {
    const href = typeof anchor.href === "string" ? anchor.href
      : anchor.getAttribute("href") || anchor.getAttribute("xlink:href");
    if (!href) return null;
    try {
      return new URL(href, document.baseURI);
    } catch {
      return null;
    }
  }
  listen.call(window, "click", event => {
    if (event.defaultPrevented || event.button !== 0 || !(event.target instanceof Element)) return;
    const anchor = event.target.closest("a[href], area[href]");
    const url = anchor ? linkTarget(anchor) : null;
    if (url === null) return;
    const sameDocument = url.origin === here.origin && url.pathname === here.pathname && url.search === here.search;
    if (sameDocument && url.hash !== "") return;
    event.preventDefault();
    if (url.origin === here.origin) {
      send("link", { kind: "design", url: bounded(url.pathname + url.hash, limits.maximumUrlBytes) });
    } else {
      send("link", { kind: "other", url: bounded(url.href, limits.maximumUrlBytes) });
    }
  });

  // Previews (design §25): inline values shown while a value is being changed. Each list keeps the
  // inline value an element had for every property it previewed, so a revert puts it back.
  const stylePreviews = new Map();
  const tweakPreviews = new Map();
  function withinBytes(text, limit) {
    return typeof text === "string" && encoder.encode(text).length <= limit;
  }
  function validPreview(entry) {
    return entry !== null && typeof entry === "object" && Number.isSafeInteger(entry.offset) && entry.offset >= 0
      && previewProperties.has(entry.property) && withinBytes(entry.value, limits.maximumStyleValueBytes);
  }
  function validTweak(entry) {
    return entry !== null && typeof entry === "object" && typeof entry.name === "string"
      && entry.name.startsWith("--") && withinBytes(entry.name, limits.maximumTokenNameBytes)
      && withinBytes(entry.value, limits.maximumStyleValueBytes);
  }
  function show(previews, element, property, value) {
    const style = element.style;
    if (style === undefined) return;
    let kept = previews.get(element);
    if (kept === undefined) {
      kept = new Map();
      previews.set(element, kept);
    }
    if (!kept.has(property)) {
      kept.set(property, { value: readStyle.call(style, property), priority: readPriority.call(style, property) });
    }
    setStyle.call(style, property, value);
  }
  function restore(previews) {
    for (const [element, kept] of previews) {
      for (const [property, { value, priority }] of kept) {
        if (value === "") removeStyle.call(element.style, property);
        else setStyle.call(element.style, property, value, priority);
      }
    }
    previews.clear();
  }

  // The host's messages: only those the browser delivered (a design's script can dispatch a
  // `message` event naming the parent as its source), from the parent window, in the protocol's envelope.
  listen.call(window, "message", event => {
    const data = event.data;
    if (!event.isTrusted || event.source !== host || data === null || typeof data !== "object" || data[versionKey] !== version
      || data.kind !== "message" || data.payload === null || typeof data.payload !== "object") return;
    const payload = data.payload;
    switch (data.name) {
      case "setTool":
        if (!tools.has(payload.tool)) return;
        tool = payload.tool;
        if (tool === "none") selectedElement = null;
        if (tool !== "select") pointer = null;
        scheduleHover();
        break;
      case "setPlaces":
        if (!Array.isArray(payload.offsets) || payload.offsets.length > limits.maximumPlaces
          || !payload.offsets.every(offset => Number.isSafeInteger(offset) && offset >= 0)) return;
        places = payload.offsets.slice();
        reportBoxes();
        if (places.length === 0) send("boxes", { places: [] });
        break;
      case "selectRelative": {
        if (tool !== "select" || !Number.isSafeInteger(payload.offset) || payload.offset < 0
          || !directions.has(payload.direction)) return;
        const matches = selectAll.call(document, `[${offsetAttribute}="${payload.offset}"]`);
        const place = matches.length === 1 ? relativeOf(matches[0], payload.direction) : null;
        if (place !== null) reportPick(place.element, place, false, false);
        break;
      }
      case "select": {
        if (tool !== "select" || !Number.isSafeInteger(payload.offset) || payload.offset < 0) return;
        const matches = selectAll.call(document, `[${offsetAttribute}="${payload.offset}"]`);
        const place = matches.length === 1 ? placeOf(matches[0]) : null;
        if (place !== null && place.element === matches[0]) reportPick(place.element, place, false, false);
        break;
      }
      case "pickAt": {
        const finite = value => typeof value === "number" && Number.isFinite(value)
          && Math.abs(value) <= limits.maximumGeometryMagnitude;
        if (tool !== "inert" || !finite(payload.x) || !finite(payload.y)) return;
        const target = elementAt.call(document, payload.x, payload.y);
        const place = target === null ? null : placeOf(target);
        if (place === null) send("clear", { shift: false });
        else reportPick(target, place, false, false);
        break;
      }
      case "measure":
        reportReady();
        reportBoxes();
        reportStepBoxes();
        break;
      case "setSteps": {
        const valid = entry => entry !== null && typeof entry === "object"
          && withinBytes(entry.step, limits.maximumIdentifierBytes)
          && withinBytes(entry.selector, limits.maximumSelectorBytes);
        if (!Array.isArray(payload.steps) || payload.steps.length > limits.maximumSteps
          || !payload.steps.every(valid)) return;
        steps = payload.steps.map(({ step, selector }) => ({ step, selector }));
        reportStepBoxes();
        break;
      }
      case "preview":
        if (!Array.isArray(payload.previews) || payload.previews.length > limits.maximumPlaces
          || !payload.previews.every(validPreview)) return;
        restore(stylePreviews);
        for (const { offset, property, value } of payload.previews) {
          for (const element of selectAll.call(document, `[${offsetAttribute}="${offset}"]`)) {
            show(stylePreviews, element, property, value);
          }
        }
        break;
      case "applyTweaks":
        if (!Array.isArray(payload.tweaks) || payload.tweaks.length > limits.maximumTweaks
          || !payload.tweaks.every(validTweak)) return;
        restore(tweakPreviews);
        if (document.documentElement === null) return;
        for (const { name, value } of payload.tweaks) show(tweakPreviews, document.documentElement, name, value);
        break;
      case "revertPreviews":
        restore(stylePreviews);
        restore(tweakPreviews);
        break;
      case "scrollTo": {
        const finite = value => typeof value === "number" && Number.isFinite(value)
          && Math.abs(value) <= limits.maximumGeometryMagnitude;
        if (!finite(payload.x) || !finite(payload.y)) return;
        scrollFollowed = true;
        scrollWindow({ left: payload.x, top: payload.y, behavior: "instant" });
        scrollReported = scrollPosition();
        break;
      }
    }
  }, true);
})
