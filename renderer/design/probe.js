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
  // navigating the frame) and, with Select, `hover`, `pick`, `clear` and `drag` (an area drawn by
  // dragging, which the host draws and keeps); every hover and pick carries the element's nearest
  // component (`componentOf` below); `boxes` follow the places
  // the host set; `scroll` follows the document's scroll position once the host sent `scrollTo`
  // (rendered review); `stepBoxes` follow the start elements of a canvas screen's steps the host set
  // with `setSteps`; with Play, a click on one of those start elements (or inside it) posts
  // `stepClicked` (and the design never sees it) and any other click `missed` (the design handles
  // it). The design's own scripts can post the same messages, so the host validates every
  // one in the core (`check_design_message`) and never acts on anything but view state. It takes
  // `setTool`, `setPlaces`, `selectRelative`, `select`, `measure`, `preview`, `applyTweaks`,
  // `revertPreviews`, `scrollTo` and `setSteps` from its parent window only, checked against the protocol's limits. Previews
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
  /** The name `element`'s markup gives it (labelled by, label, alt, labels, title), or "" without one. */
  function labelOf(element) {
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
    return "";
  }
  function nameOf(element) {
    return labelOf(element) || excerpt(element.textContent || "", limits.maximumExcerptCharacters);
  }

  // Components (design §6): the nearest meaningful unit around a pointed element, sent with every
  // hover and pick, so the agent can tell whether the person means the element, its row, column or
  // siblings, or the whole component. Deterministic, from the element up to (not including) html,
  // body and main: cells, rows and items are passed over; the first widget (a table, form, list,
  // fieldset, figure, dialog, custom element, or an element with such a role) is the component at
  // any size; otherwise the walk stops before an element covering more than 60% of the viewport, and
  // below that the first sectioning or landmark element, or a container repeating the structure the
  // element is in (at least two children, and at least half of them, with the tag and classes of the
  // child on the way), is the component. Without one, the component is the last element passed (the
  // largest below the cutoff), or none when that is the pointed element itself.
  const widgetTags = new Set(["table", "form", "ul", "ol", "dl", "menu", "fieldset", "figure", "dialog"]);
  const widgetRoles = new Set([
    "grid", "treegrid", "table", "list", "listbox", "tablist", "menu", "menubar", "toolbar", "radiogroup",
    "tree", "feed", "form", "dialog", "alertdialog", "figure",
  ]);
  const sectionTags = new Set(["nav", "header", "footer", "section", "article", "aside", "details"]);
  const sectionRoles = new Set(["region", "group", "navigation", "banner", "contentinfo", "complementary", "search", "article"]);
  const partTags = new Set(["td", "th", "tr", "li", "dt", "dd", "option", "thead", "tbody", "tfoot", "caption", "summary", "legend"]);
  const partRoles = new Set([
    "cell", "gridcell", "row", "rowgroup", "rowheader", "columnheader", "listitem", "option", "tab", "menuitem",
    "treeitem", "radio",
  ]);
  const componentStops = new Set(["html", "body", "main"]);
  const componentCoverage = 0.6;
  const headingTags = new Set(["caption", "figcaption", "legend", "summary", "h1", "h2", "h3", "h4", "h5", "h6"]);

  function signatureOf(element) {
    return `${element.localName}.${Array.from(element.classList).sort().join(".")}`;
  }
  /** Whether `container` repeats the structure of its child `child`. */
  function repeats(container, child) {
    const children = container.children;
    if (children.length < 2) return false;
    const signature = signatureOf(child);
    let same = 0;
    for (const sibling of children) if (signatureOf(sibling) === signature) same += 1;
    return same >= 2 && same * 2 >= children.length;
  }
  function covers(element) {
    const root = document.documentElement;
    const viewport = (root ? root.clientWidth : 0) * (root ? root.clientHeight : 0);
    const rect = rectOf.call(element);
    return viewport > 0 && rect.width * rect.height > componentCoverage * viewport;
  }
  function isPart(element) {
    return partTags.has(element.localName) || partRoles.has(roleOf(element));
  }
  function isWidget(element) {
    return widgetTags.has(element.localName) || element.localName.includes("-") || widgetRoles.has(roleOf(element));
  }
  function isSection(element) {
    return sectionTags.has(element.localName) || sectionRoles.has(roleOf(element));
  }
  /**
   * The nearest component of `start`, `{ component, child }` with the component's child on the way
   * (null when the component is `start`), or null. `child` is the element `start` was reached from,
   * null when `start` is the pointed element itself.
   */
  function componentOf(start, child = null) {
    let passed = null;
    let below = child;
    for (let node = start; node !== null; node = parentOf(node)) {
      if (componentStops.has(node.localName)) break;
      if (!isPart(node)) {
        if (isWidget(node)) return { component: node, child: below };
        if (covers(node)) break;
        if (isSection(node) || (below !== null && repeats(node, below))) return { component: node, child: below };
        passed = { component: node, child: below };
      }
      below = node;
    }
    return passed === null || (passed.component === start && child === null) ? null : passed;
  }
  /** The rows of `table` in order, those of its row groups included. */
  function rowsOf(table) {
    const rows = [];
    for (const child of table.children) {
      if (child.localName === "tr") rows.push(child);
      else if (child.localName === "thead" || child.localName === "tbody" || child.localName === "tfoot") {
        for (const row of child.children) if (row.localName === "tr") rows.push(row);
      }
    }
    return rows;
  }
  function cellsOf(row) {
    return Array.from(row.children).filter(cell => cell.localName === "td" || cell.localName === "th");
  }
  /** The cell of `table` that `element` is or is in, with its row, column and headers, or null. */
  function cellOf(element, table) {
    let cell = element;
    while (cell !== null && cell !== table && cell.localName !== "td" && cell.localName !== "th") cell = parentOf(cell);
    if (cell === null || cell === table) return null;
    const rows = rowsOf(table);
    const row = rows.indexOf(cell.parentElement);
    if (row < 0) return null;
    const column = cellsOf(rows[row]).indexOf(cell);
    const limit = limits.maximumExcerptCharacters;
    const header = candidate => candidate !== undefined && candidate !== cell && candidate.localName === "th"
      ? excerpt(candidate.textContent || "", limit) : "";
    return {
      row: row + 1,
      column: column + 1,
      rowHeader: header(cellsOf(rows[row])[0]),
      columnHeader: rows[0] === rows[row] ? "" : header(cellsOf(rows[0])[column]),
    };
  }
  /**
   * What a hover or pick says about `found` (from `componentOf`) around the pointed `element`: its
   * place, tag, role, name, size and box, and the element's cell (in a table) or the position of the
   * child holding it; null without a place.
   */
  function componentReport(found, element) {
    if (found === null) return null;
    const { component, child } = found;
    const place = placeOf(component);
    if (place === null) return null;
    const table = component.localName === "table";
    const cell = table ? cellOf(element, component) : null;
    const items = table ? rowsOf(component).length : component.children.length;
    // Without a label, the component is named by its own caption or heading (a child of it).
    const heading = Array.prototype.find.call(component.children, candidate => headingTags.has(candidate.localName));
    return {
      offset: place.offset,
      reason: place.reason,
      tag: bounded(component.localName, limits.maximumTagBytes),
      role: roleOf(component),
      name: labelOf(component) || (heading === undefined ? "" : excerpt(heading.textContent || "", limits.maximumExcerptCharacters)),
      children: Math.min(items, limits.maximumChildren),
      bounds: boundsOf(component),
      item: cell !== null || child === null || table ? null
        : Math.min(Array.prototype.indexOf.call(component.children, child) + 1, limits.maximumChildren),
      cell,
    };
  }

  // Hover: one report per frame while the pointer moves, only when the place, its box or its
  // component changed. The component found for the hovered element is kept until the pointer moves
  // to another element or the document changes.
  let pointer = null;
  let hoverScheduled = false;
  let hovered = { offset: null, bounds: null, component: null };
  let foundFor = { element: null, found: null };
  function foundComponentOf(element) {
    if (foundFor.element !== element) foundFor = { element, found: componentOf(element) };
    return foundFor.found;
  }
  function sameBox(a, b) {
    return a === b || (a !== null && b !== null && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height);
  }
  /** Whether two component reports name the same component, box and position (`componentReport`). */
  function sameComponent(a, b) {
    if (a === null || b === null) return a === b;
    return a.offset === b.offset && a.children === b.children && a.item === b.item && sameBox(a.bounds, b.bounds)
      && (a.cell === null ? b.cell === null : b.cell !== null && a.cell.row === b.cell.row && a.cell.column === b.cell.column);
  }
  function reportHover() {
    hoverScheduled = false;
    const place = tool === "select" && pointer !== null && !(press !== null && press.dragging) ? placeOf(pointer) : null;
    const offset = place === null ? null : place.offset;
    const bounds = place === null ? null : boundsOf(place.element);
    const component = place === null ? null : componentReport(foundComponentOf(pointer), pointer);
    if (offset === hovered.offset && sameBox(bounds, hovered.bounds) && sameComponent(component, hovered.component)) return;
    hovered = { offset, bounds, component };
    send("hover", { offset, bounds, component });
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
    // Scrolling while dragging moves the press's corner with the content.
    if (press !== null && press.dragging) scheduleDrag();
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

  // Report scroll after a host scroll command or a fragment load. A position set by the host is
  // not reported back, so two sides of a rendered review do not echo.
  let scrollFollowed = here.hash !== "";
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
    foundFor = { element: null, found: null };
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
  // Drag (design §6): with Select, pressing and moving at least `minimumDragSize` CSS pixels draws an
  // area instead of picking. The probe reports the rectangle from the press to the pointer, inside
  // the viewport, once per frame while dragging and once more when released; the click that ends
  // the drag picks nothing. The host draws it above the frame and keeps it as an area place. A
  // press the browser cancels, or whose release the frame never saw (the pointer moves with the
  // button up), ends with a cancelled drag, which the host forgets.
  const minimumDragSize = 4;
  // The primary button's press: where it started in document coordinates (so the corner stays on
  // the content when the document scrolls while dragging), where the pointer is in the viewport,
  // and whether it became a drag.
  let press = null;
  let dragScheduled = false;
  let clickEndsDrag = false;
  /** The rectangle from the press to the pointer, in viewport coordinates inside the viewport. */
  function dragBox() {
    const root = document.documentElement;
    const width = root ? root.clientWidth : 0;
    const height = root ? root.clientHeight : 0;
    const clamp = (value, limit) => Math.min(Math.max(value, 0), limit);
    const startX = clamp(press.x - window.scrollX, width);
    const startY = clamp(press.y - window.scrollY, height);
    const x = clamp(press.clientX, width);
    const y = clamp(press.clientY, height);
    const left = Math.round(Math.min(startX, x));
    const top = Math.round(Math.min(startY, y));
    return {
      x: left, y: top, width: Math.round(Math.max(startX, x)) - left, height: Math.round(Math.max(startY, y)) - top,
    };
  }
  function reportDrag() {
    dragScheduled = false;
    if (press !== null && press.dragging) send("drag", { ...dragBox(), done: false, cancelled: false, shift: false });
  }
  function scheduleDrag() {
    if (dragScheduled) return;
    dragScheduled = true;
    nextFrame(reportDrag);
  }
  function pressStart(event) {
    if (event.button !== 0) return;
    press = {
      pointer: event.pointerId,
      x: event.clientX + window.scrollX,
      y: event.clientY + window.scrollY,
      clientX: event.clientX,
      clientY: event.clientY,
      dragging: false,
    };
    clickEndsDrag = false;
  }
  function pressMove(event) {
    if (press === null || event.pointerId !== press.pointer) return;
    if ((event.buttons & 1) === 0) {
      pressCancel();
      return;
    }
    press.clientX = event.clientX;
    press.clientY = event.clientY;
    if (!press.dragging) {
      if (Math.abs(event.clientX + window.scrollX - press.x) < minimumDragSize
        && Math.abs(event.clientY + window.scrollY - press.y) < minimumDragSize) return;
      collapseTextSelection();
      press.dragging = true;
    }
    scheduleDrag();
  }
  function pressEnd(event) {
    if (event.button !== 0 || press === null || event.pointerId !== press.pointer) return;
    press.clientX = event.clientX;
    press.clientY = event.clientY;
    const box = press.dragging ? dragBox() : null;
    press = null;
    if (box === null) return;
    clickEndsDrag = true;
    send("drag", { ...box, done: true, cancelled: false, shift: event.shiftKey });
  }
  /** Ends the press without an area; a drag in progress is told to the host as cancelled. */
  function pressCancel() {
    const dragging = press !== null && press.dragging;
    press = null;
    if (dragging) send("drag", { x: 0, y: 0, width: 0, height: 0, done: true, cancelled: true, shift: false });
  }
  listen.call(window, "pointermove", event => {
    if (tool !== "select") return;
    pointer = targetOf(event);
    pressMove(event);
    scheduleHover();
  }, true);
  listen.call(window, "pointercancel", pressCancel, true);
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
      if (tool === "select" && type === "pointerdown") pressStart(event);
      if (tool === "select" && type === "pointerup") pressEnd(event);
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
      component: componentReport(componentOf(target), target),
      shift,
      double,
    });
  }
  /**
   * Alt-click: picks the nearest component of `target`; inside the selected element, the component
   * above it, so repeating it climbs. Without a component, the place's parent with a place of its
   * own (or the place itself) as before.
   */
  function reportComponentPick(target, place, shift) {
    const inside = selectedElement !== null && selectedElement.contains(target);
    const above = inside ? parentOf(selectedElement) : null;
    const found = !inside ? componentOf(target) : above === null ? null : componentOf(above, selectedElement);
    const componentPlace = found === null ? null : placeOf(found.component);
    if (componentPlace !== null && componentPlace.element !== selectedElement) {
      reportPick(found.component, componentPlace, shift, false);
      return;
    }
    const from = inside ? selectedElement : place.element;
    const parent = relativeOf(from, "parent") || placeOf(from);
    reportPick(parent === null ? target : parent.element, parent === null ? place : parent, shift, false);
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
    if (clickEndsDrag) {
      // The release of a drag drew an area; it picks nothing.
      clickEndsDrag = false;
      return;
    }
    // A pick or a clear ends a text selection the person made (or Select all made) in the design.
    collapseTextSelection();
    const target = targetOf(event);
    const place = target === null ? null : placeOf(target);
    if (place === null) {
      selectedElement = null;
      send("clear", { shift: event.shiftKey });
      return;
    }
    // Alt-click picks the component even when its children fill its entire box.
    if (event.altKey) reportComponentPick(target, place, event.shiftKey);
    else reportPick(target, place, event.shiftKey, event.detail === 2);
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
    // Custom schemes can have a serialized origin of "null", just like unrelated local URLs.
    const sameSite = url.protocol === here.protocol && url.host === here.host && !url.username && !url.password;
    const sameDocument = sameSite && url.pathname === here.pathname && url.search === here.search;
    if (sameDocument && url.hash !== "") return;
    event.preventDefault();
    if (!event.isTrusted) return;
    const target = sameSite ? url.pathname + url.hash : url.href;
    // Truncating a URL could turn it into a different valid destination.
    if (encoder.encode(target).length > limits.maximumUrlBytes) return;
    send("link", { kind: sameSite ? "design" : "other", url: target });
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
        if (tool !== "select") {
          pointer = null;
          press = null;
        }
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
