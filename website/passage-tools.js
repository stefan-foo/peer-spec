(() => {
  const main = document.querySelector("main");
  const drawer = window.PeerSpecPassages;
  const history = document.querySelector("[data-passage-history]");
  if (!main || !drawer || !history) return;
  const controls = document.createElement("aside");
  controls.dataset.passageControls = "";
  controls.id = "try-a-note";
  controls.setAttribute("aria-label", "Passage tools");
  const toolViewport = matchMedia("(pointer: coarse), (max-width: 44.99rem), (hover: hover) and (pointer: fine)");

  const readable = "h1,h2,h3,h4,h5,p,li,dt,dd,pre,blockquote,th,td";
  const excluded = "figure,nav,form,fieldset,summary,button,label,[data-passage-controls],[hidden],[contenteditable=true]";
  const interactive = "a,button,input,textarea,select,summary,label,[contenteditable=true],[role=button]";
  const recipients = { c: "Chat", a: "Your agent" };
  let toolsDismissed = false;

  function dismissButton(label) {
    return '<button type="button" class="passage-dismiss" aria-label="' + label + '" title="' + label + '">' +
      '<svg aria-hidden="true" width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" ' +
      'stroke-width="1.8" stroke-linecap="round"><path d="M3.5 3.5l9 9m0-9-9 9"/></svg></button>';
  }

  function choices(attribute) {
    return Object.entries(recipients).map(([key, recipient]) =>
      '<button type="button" ' + attribute + '="' + recipient + '" aria-keyshortcuts="' + key.toUpperCase() +
      '">' + recipient + ' <kbd aria-hidden="true">' + key.toUpperCase() + '</kbd></button>'
    ).join("");
  }

  controls.innerHTML = '<span class="passage-instruction" aria-live="polite"></span>' +
    '<div class="passage-buttons" role="group" aria-label="Choose a passage tool">' + choices("data-passage-mode") +
    '</div><span class="passage-cue" aria-hidden="true" hidden>Try it on a passage<i></i></span>' +
    dismissButton("Hide passage tools");
  document.body.append(controls);
  const hint = controls.querySelector(".passage-instruction");
  const modeButtons = [...controls.querySelectorAll("[data-passage-mode]")];
  const cue = controls.querySelector(".passage-cue");
  const phoneWidth = window.PeerSpecNavigation.phoneWidth;
  history.hidden = false;
  const balloon = document.createElement("div");
  balloon.id = "passage-balloon";
  balloon.setAttribute("role", "toolbar");
  balloon.setAttribute("aria-label", "Discuss the selection");
  balloon.hidden = true;
  balloon.innerHTML = choices("data-recipient") + dismissButton("Dismiss selection actions");
  const balloonDismiss = balloon.querySelector(".passage-dismiss");
  document.body.append(balloon);

  let mode = null;
  let pointed = null;
  let pointedWord = null;
  let pointedByKeyboard = false;
  const targets = window.PeerSpecPassageTargets(main);
  let offered = null;
  let tapped = null;
  let dragging = false;
  let frame = 0;
  let pointerFrame = 0;
  let pendingPointer = null;
  let touch = false;
  let modeFocus = null;
  let held = null;
  let suppressed = null;

  function setToolsDismissed(value) {
    toolsDismissed = value;
    fitTools();
  }

  function keepHighlight(range) {
    held = range;
    if (!window.CSS?.highlights || !window.Highlight) return;
    if (range) CSS.highlights.set("passage-kept", new Highlight(range));
    else CSS.highlights.delete("passage-kept");
  }

  function element(node) {
    return node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
  }

  function blockAt(node) {
    const target = element(node);
    if (!main.contains(target) || target.closest(excluded)) return null;
    return target.closest(readable);
  }

  function selectionRange() {
    const selection = window.getSelection();
    if (!selection?.rangeCount || selection.isCollapsed) return null;
    const range = selection.getRangeAt(0);
    if (!blockAt(range.startContainer) || !blockAt(range.endContainer) || !range.toString().trim()) return null;
    const container = element(range.commonAncestorContainer);
    // A drag across sections must not quote form controls or navigation between them.
    if ([...container.querySelectorAll(excluded)].some(node => range.intersectsNode(node))) return null;
    return range.cloneRange();
  }

  function whole(block) {
    const range = document.createRange();
    range.selectNodeContents(block);
    return range;
  }

  function point(block, word = null, fromKeyboard = false) {
    pointedByKeyboard = fromKeyboard;
    if (block === pointed && word === pointedWord) return;
    targets.paint(block, word);
    if (block !== pointed) {
      pointed?.classList.remove("passage-pointed");
      pointed = block;
      pointed?.classList.add("passage-pointed");
    }
    pointedWord = word;
  }

  function clearPendingPointer() {
    if (pointerFrame) cancelAnimationFrame(pointerFrame);
    pointerFrame = 0;
    pendingPointer = null;
  }

  function setMode(next) {
    mode = next;
    if (next) cue.hidden = true;
    clearPendingPointer();
    point(null);
    main.toggleAttribute("data-passage-picking", Boolean(mode));
    controls.toggleAttribute("data-picking", Boolean(mode));
    for (const button of modeButtons) button.setAttribute("aria-pressed", String(button.dataset.passageMode === mode));
    hint.textContent = mode ? "Select a passage." : "Select text on this page, or choose a tool.";
    if (mode) balloon.hidden = true;
  }

  function renderBalloon() {
    frame = 0;
    if (mode || dragging || drawer.isOpen || document.querySelector("dialog[open]")) {
      balloon.hidden = true;
      return;
    }
    // Keyboard focus may collapse the browser selection as it enters the balloon.
    if (!balloon.contains(document.activeElement) || balloon.hidden) offered = selectionRange() || tapped;
    const rect = offered && [...offered.getClientRects()].find(box =>
      box.height > 0 && box.width > 0 && box.bottom > 0 && box.top < window.innerHeight);
    const dismissed = suppressed && offered && suppressed.startContainer === offered.startContainer &&
      suppressed.endContainer === offered.endContainer && suppressed.startOffset === offered.startOffset &&
      suppressed.endOffset === offered.endOffset;
    balloon.hidden = !rect || Boolean(dismissed);
    if (balloon.hidden) return;
    keepHighlight(offered);
    cue.hidden = true;
    const { width, height } = balloon.getBoundingClientRect();
    // The desktop close button straddles the corner. Include its overhang when fitting the popup.
    const edge = 6 + Math.max(0, -balloonDismiss.offsetTop);
    const left = Math.max(6, Math.min(rect.left, document.documentElement.clientWidth - width - edge));
    const top = rect.top >= height + edge + 6 ? rect.top - height - 6 : Math.min(window.innerHeight - height - 6, rect.bottom + 6);
    balloon.style.left = left + "px";
    balloon.style.top = Math.max(edge, top) + "px";
  }

  function scheduleBalloon() {
    if (!frame) frame = requestAnimationFrame(renderBalloon);
  }

  function dismissSelection() {
    tapped = offered = suppressed = null;
    balloon.hidden = true;
    keepHighlight(null);
    window.getSelection()?.removeAllRanges();
  }

  function focusBlock(block, scroll = false) {
    if (!block.hasAttribute("tabindex")) {
      block.tabIndex = -1;
      block.addEventListener("blur", () => block.removeAttribute("tabindex"), { once: true });
    }
    block.focus({ preventScroll: !scroll });
  }

  function open(range, recipient, kind = "selection") {
    const block = blockAt(range.startContainer);
    const origin = modeFocus?.isConnected && !phoneWidth.matches && !controls.hidden ? modeFocus : block;
    modeFocus = null;
    const anchor = range.cloneRange();
    setMode(null);
    // The discussion owns the highlight from here, including clearing it on close.
    dismissSelection();
    drawer.open({range: anchor, recipient, kind, returnFocus() {
      history.classList.toggle("contains-notes", drawer.hasThreads);
      if (origin?.isConnected) focusBlock(origin);
    }});
  }

  function availableBlocks() {
    return [...main.querySelectorAll(readable)].filter(node =>
      !node.closest(excluded) && !node.querySelector(readable) && node.getClientRects().length && node.textContent.trim());
  }

  function cancelMode() {
    setMode(null);
    if (modeFocus) (phoneWidth.matches ? history : modeFocus).focus({preventScroll: true});
    modeFocus = null;
  }

  function toggleMode(recipient) {
    const selected = selectionRange() || tapped || (balloon.contains(document.activeElement) && offered);
    if (selected) return open(selected, recipient, selected === tapped ? "block" : "selection");
    if (mode === recipient) return cancelMode();
    modeFocus = modeButtons.find(button => button.dataset.passageMode === recipient);
    setMode(recipient);
  }

  for (const button of modeButtons) {
    button.addEventListener("pointerdown", event => {
      if (selectionRange() || tapped) event.preventDefault();
    });
    button.addEventListener("click", () => toggleMode(button.dataset.passageMode));
  }
  drawer.phoneActions.innerHTML = '<p>Choose a tool, then tap a passage to try the demo.</p>';
  for (const recipient of Object.values(recipients)) {
    const button = document.createElement("button");
    button.type = "button";
    button.value = recipient;
    button.textContent = recipient;
    button.addEventListener("click", () => {
      drawer.close();
      setToolsDismissed(false);
      toggleMode(recipient);
      modeFocus?.focus({preventScroll: true});
    });
    drawer.phoneActions.append(button);
  }
  controls.querySelector(".passage-dismiss").addEventListener("pointerdown", event => event.preventDefault());
  controls.querySelector(".passage-dismiss").addEventListener("click", () => {
    const focused = controls.contains(document.activeElement);
    modeFocus = null;
    cue.hidden = true;
    if (phoneWidth.matches) setMode(null);
    else setToolsDismissed(true);
    if (focused) history.focus({preventScroll: true});
  });
  history.addEventListener("click", () => {
    if (phoneWidth.matches && document.querySelector('#passage-drawer[open][data-passage-view="list"]')) {
      drawer.close();
      history.focus({preventScroll: true});
      return;
    }
    setMode(null);
    modeFocus = null;
    dismissSelection();
    drawer.showList(() => { history.classList.toggle("contains-notes", drawer.hasThreads); history.focus(); },
      toolsDismissed && toolViewport.matches ? () => {
        setToolsDismissed(false);
        modeButtons[0].focus({preventScroll: true});
      } : null);
  });
  balloon.addEventListener("pointerdown", event => event.preventDefault());
  balloon.addEventListener("focusout", scheduleBalloon);
  balloon.addEventListener("click", event => {
    if (event.target.closest(".passage-dismiss")) {
      suppressed = offered?.cloneRange() || null;
      const block = suppressed && blockAt(suppressed.startContainer);
      if (block && balloon.contains(document.activeElement)) focusBlock(block);
      balloon.hidden = true;
      tapped = offered = null;
      return;
    }
    const recipient = event.target.closest("[data-recipient]")?.dataset.recipient;
    if (offered && recipient) open(offered, recipient, offered === tapped ? "block" : "selection");
  });

  document.addEventListener("pointerdown", event => {
    if (balloon.contains(event.target) || controls.contains(event.target) || drawer.isOpen) return;
    tapped = null;
    suppressed = null;
    if (held) keepHighlight(null);
    clearPendingPointer();
    dragging = true;
    touch = event.pointerType === "touch";
    balloon.hidden = true;
    if (mode && touch && event.isPrimary && !event.target.closest(interactive)) point(blockAt(event.target));
  });
  function endDrag() {
    dragging = false;
    scheduleBalloon();
  }
  document.addEventListener("pointerup", event => {
    endDrag();
    const range = mode && !event.target.closest(interactive) && selectionRange();
    if (range && main.contains(event.target)) open(range, mode);
  });
  document.addEventListener("pointercancel", () => {
    if (touch) point(null);
    endDrag();
  });
  main.addEventListener("pointermove", event => {
    if (!mode || dragging || event.pointerType === "touch") return;
    pendingPointer = event;
    if (pointerFrame) return;
    pointerFrame = requestAnimationFrame(() => {
      const { target, clientX, clientY } = pendingPointer;
      pointerFrame = 0;
      pendingPointer = null;
      const block = target.closest(interactive) ? null : blockAt(target);
      point(block, targets.wordAt(block, clientX, clientY));
    });
  });
  main.addEventListener("pointerleave", () => {
    clearPendingPointer();
    if (!pointedByKeyboard) point(null);
  });
  main.addEventListener("focusout", event => {
    if (pointedByKeyboard && event.target === pointed) point(null);
  });
  main.addEventListener("click", event => {
    if (drawer.isOpen || event.defaultPrevented || event.target.closest(interactive) || event.button !== 0) return;
    const block = blockAt(event.target);
    if (!block) return;
    if (mode) {
      const selected = selectionRange();
      const word = !touch && event.detail ? targets.wordAt(block, event.clientX, event.clientY) : null;
      open(selected || word || whole(block), mode, selected ? "selection" : word ? "word" : "block");
    }
    else if (touch && !selectionRange()) {
      tapped = whole(block);
      scheduleBalloon();
    }
  });

  document.addEventListener("keydown", event => {
    if (event.defaultPrevented || event.isComposing || drawer.isOpen || document.querySelector("dialog[open]") ||
        event.ctrlKey || event.metaKey || event.altKey || event.target.closest("input,textarea,select,[contenteditable=true]")) return;
    const key = event.key;
    if (key === "Escape" && (mode || held || !balloon.hidden)) {
      cancelMode();
      dismissSelection();
      return;
    }
    if (!balloon.hidden && key === "Tab" && !event.shiftKey && !balloon.contains(event.target)) {
      event.preventDefault();
      balloon.querySelector("button").focus({ preventScroll: true });
      return;
    }
    if (event.target.closest(interactive) && !controls.contains(event.target) && !balloon.contains(event.target)) return;
    const recipient = recipients[key.toLowerCase()];
    if (recipient && !event.repeat) {
      event.preventDefault();
      if (toolsDismissed && toolViewport.matches) setToolsDismissed(false);
      toggleMode(recipient);
      return;
    }
    if (!mode) return;
    const block = blockAt(event.target) || pointed;
    if (block && (key === "Enter" || key === " ")) {
      event.preventDefault();
      const selected = selectionRange();
      const word = block === pointed ? pointedWord : null;
      open(selected || word || whole(block), mode, selected ? "selection" : word ? "word" : "block");
    } else if (key === "ArrowDown" || key === "ArrowUp") {
      const blocks = availableBlocks();
      let index = blocks.indexOf(block);
      if (index === -1) {
        const visible = blocks.findIndex(node => node.getBoundingClientRect().bottom > 0);
        index = Math.max(0, visible) + (key === "ArrowDown" ? -1 : 1);
      }
      const next = blocks[Math.max(0, Math.min(blocks.length - 1, index + (key === "ArrowDown" ? 1 : -1)))];
      if (next) {
        event.preventDefault();
        clearPendingPointer();
        focusBlock(next, true);
        point(next, null, true);
      }
    }
  });

  document.addEventListener("selectionchange", scheduleBalloon);
  function viewportChanged() {
    clearPendingPointer();
    if (pointedByKeyboard) targets.paint(pointed, null);
    else point(null);
    scheduleBalloon();
  }
  window.addEventListener("resize", viewportChanged);
  window.addEventListener("scroll", viewportChanged, { passive: true });
  function fitTools() {
    controls.hidden = !toolViewport.matches || toolsDismissed;
    if (controls.hidden && mode) setMode(null);
  }
  fitTools();
  toolViewport.addEventListener("change", fitTools);
  setMode(null);
  if (controls.isConnected && "IntersectionObserver" in window) {
    const observer = new IntersectionObserver(entries => {
      if (!entries[0].isIntersecting) return;
      observer.disconnect();
      if (mode || drawer.isOpen || !balloon.hidden) return;
      cue.hidden = false;
      window.setTimeout(() => { cue.hidden = true; }, 5200);
    });
    observer.observe(controls);
  }
})();
