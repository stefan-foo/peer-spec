(() => {
  const threads = new Set();
  let ui;
  let current = null;
  let openPicker = null;
  let restoreFocus = null;
  let restoreTools = null;
  const models = {
    duck: { name: "Rubber Duck", levels: ["Squeak", "Pond-er", "Deep dive"], reply: "That’s the whole demo. My other response is a squeak. Bring your own agent to PeerSpec for a second opinion." },
    reviewer: { name: "Spec reviewer", levels: ["Skim", "Squint", "Nitpick"], reply: "What example would show that this passage is satisfied? Bring your own agent to PeerSpec to review the requirement and its examples." },
    download: { name: "Download PeerSpec", levels: [], reply: "I have one tool. It’s the download link below. Open your repository in PeerSpec and ask your own agent about this line." },
  };

  function holidayGreeting(date) {
    const month = date.getMonth() + 1;
    const day = date.getDate();
    if (month === 12 && (day === 24 || day === 25)) return "Merry Christmas! I hope there’s time for a long lunch and a little catching up.";
    if ((month === 12 && day === 31) || (month === 1 && day === 1)) return "Happy New Year! 🎉 May your first build of the year pass on the first try.";
    if (month === 1 && (day === 6 || day === 7)) return "Wishing you and your loved ones a peaceful Orthodox Christmas.";
    return "";
  }

  function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  const phoneActions = element("div", "passage-start");

  function iconButton(className, label, path) {
    const button = element("button", className);
    button.type = "button";
    button.title = label;
    button.setAttribute("aria-label", label);
    button.innerHTML = '<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="' + path + '"/></svg>';
    return button;
  }

  function desktopTool(label, path) {
    const button = iconButton("passage-desktop-tool", label, path);
    button.disabled = true;
    return button;
  }

  function createDrawer() {
    const dialog = element("dialog");
    dialog.id = "passage-drawer";
    dialog.setAttribute("aria-labelledby", "passage-drawer-title");
    const bar = element("header", "passage-drawer-bar");
    const back = iconButton("passage-icon", "Back to discussions", "m10.5 2-6 6 6 6");
    back.id = "passage-drawer-back";
    const title = element("h2", "", "Discussions");
    title.id = "passage-drawer-title";
    title.tabIndex = -1;
    const dismiss = iconButton("passage-icon", "Close discussions", "m3 3 10 10m0-10L3 13");
    dismiss.id = "passage-drawer-close";
    bar.append(back, title, dismiss);

    const thread = element("div", "passage-thread");
    const anchor = element("button", "passage-anchor");
    anchor.type = "button";
    const location = element("span", "passage-location");
    const quote = element("span");
    quote.id = "passage-drawer-quote";
    anchor.append(location, quote);
    const log = element("div", "passage-transcript");
    log.setAttribute("role", "log");
    log.setAttribute("aria-label", "Messages");
    const form = element("form", "passage-composer");
    const input = element("textarea");
    input.id = "passage-drawer-input";
    input.rows = 3;
    input.setAttribute("aria-label", "Message");
    const sendRow = element("div", "passage-send-row");
    const tools = element("div", "passage-composer-tools");
    tools.append(
      desktopTool("Attach files in the desktop app", "M10.6 4.6 5.4 9.8a1.4 1.4 0 0 0 2 2l5.5-5.5a2.8 2.8 0 0 0-4-4L3.4 7.8a4.2 4.2 0 0 0 6 6l4.4-4.4"),
      desktopTool("Dictate in the desktop app", "M5.75 4a2.25 2.25 0 0 1 4.5 0v4a2.25 2.25 0 0 1-4.5 0z M3.5 7.5v.5a4.5 4.5 0 0 0 9 0v-.5 M8 12.5v2"),
    );
    const end = element("div", "passage-composer-end");
    const access = desktopTool("Agent access in this demo: read only", "M3.25 7h9.5v7h-9.5z M5.5 7V4.5a2.5 2.5 0 0 1 5 0V7");
    const model = element("button", "passage-model-trigger");
    model.type = "button";
    model.id = "passage-model-trigger";
    model.setAttribute("aria-controls", "passage-model-options");
    model.setAttribute("aria-haspopup", "dialog");
    model.setAttribute("aria-expanded", "false");
    const options = element("div", "passage-model-options");
    options.id = "passage-model-options";
    options.popover = "manual";
    options.setAttribute("role", "dialog");
    options.setAttribute("aria-label", "Model and reasoning");
    options.hidden = true;
    const choices = element("fieldset");
    choices.className = "passage-model-list";
    choices.append(element("legend", "", "Model"));
    for (const [value, choice] of Object.entries(models)) {
      const label = element("label");
      const radio = element("input");
      radio.type = "radio";
      radio.name = "passage-model";
      radio.value = value;
      label.append(radio, document.createTextNode(choice.name));
      choices.append(label);
      radio.addEventListener("change", () => {
        current.model = value;
        updateModel();
        radio.focus({preventScroll: true});
        positionPicker();
      });
    }
    const reasoning = element("fieldset", "passage-reasoning");
    reasoning.append(element("legend", "", "Reasoning"));
    const segments = element("div", "passage-levels");
    reasoning.append(segments);
    const download = element("a", "passage-download-level", "Download PeerSpec");
    download.href = "download.html";
    options.append(choices, reasoning, download);
    const pill = element("div", "passage-send-pill");
    const to = element("button", "passage-to");
    to.type = "button";
    to.title = "Who the next message goes to";
    to.setAttribute("aria-haspopup", "menu");
    to.setAttribute("aria-expanded", "false");
    const recipient = element("span");
    recipient.id = "passage-drawer-recipient";
    recipient.setAttribute("aria-hidden", "true");
    const recipients = element("div", "passage-recipient-menu");
    recipients.id = "passage-recipient-menu";
    recipients.popover = "manual";
    recipients.hidden = true;
    recipients.setAttribute("role", "menu");
    recipients.setAttribute("aria-label", "Send to");
    to.setAttribute("aria-controls", recipients.id);
    const heading = element("div", "passage-menu-heading", "Send to");
    heading.setAttribute("aria-hidden", "true");
    recipients.append(heading);
    for (const name of ["Chat", "Your agent"]) {
      const item = element("button", "", name);
      item.type = "button";
      item.value = name;
      item.tabIndex = -1;
      item.setAttribute("role", "menuitemradio");
      recipients.append(item);
    }
    const send = iconButton("passage-icon", "Send message", "M8 14V2M3.75 6.25 8 2l4.25 4.25");
    send.id = "passage-drawer-send";
    send.type = "submit";
    to.append(recipient);
    pill.append(to, send);
    end.append(access, model, pill);
    sendRow.append(tools, end);
    form.append(input, sendRow);
    thread.append(anchor, log, form, options, recipients);
    const list = element("div", "passage-thread-list");
    // The phone navigation also lives in the modal, but stays still as the sheet moves.
    const surface = element("div", "passage-drawer-surface");
    surface.addEventListener("transitionend", positionPicker);
    surface.append(bar, thread, list);
    dialog.append(surface);
    document.body.append(dialog);

    back.addEventListener("click", () => showThreadList(current));
    dismiss.addEventListener("click", close);
    for (const [trigger, panel] of [[model, options], [to, recipients]]) {
      trigger.addEventListener("click", () => {
        if (openPicker?.panel === panel) closePicker();
        else showPicker(trigger, panel);
      });
      trigger.addEventListener("keydown", event => {
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
          event.preventDefault();
          showPicker(trigger, panel);
        }
      });
    }
    const dismissPickerOutside = event => {
      if (openPicker && !openPicker.panel.contains(event.target) && !openPicker.trigger.contains(event.target)) closePicker(false);
    };
    document.addEventListener("pointerdown", dismissPickerOutside);
    document.addEventListener("focusin", dismissPickerOutside);
    anchor.addEventListener("click", () => {
      const range = current.range;
      const start = range.startContainer;
      const block = start.nodeType === Node.ELEMENT_NODE ? start : start.parentElement;
      close();
      if (!block.hasAttribute("tabindex") && block.tabIndex < 0) block.tabIndex = -1;
      block.focus({preventScroll: true});
      window.scrollBy({top: range.getBoundingClientRect().top - window.innerHeight / 3, behavior: "instant"});
    });
    recipients.addEventListener("keydown", event => {
      if (event.key === "Tab") {
        closePicker();
        return;
      }
      const items = [...recipients.querySelectorAll("button")];
      const index = items.indexOf(document.activeElement);
      let next;
      switch (event.key) {
        case "Home": next = 0; break;
        case "End": next = items.length - 1; break;
        case "ArrowDown": next = (index + 1) % items.length; break;
        case "ArrowUp": next = (index + items.length - 1) % items.length; break;
        default: return;
      }
      event.preventDefault();
      items[next].focus({preventScroll: true});
    });
    recipients.addEventListener("click", event => {
      const item = event.target.closest("button");
      if (!item) return;
      const next = item.value;
      closePicker(false);
      const existing = findThread(current.range, next);
      if (existing || current.messages.length) {
        saveDraft();
        const nextThread = existing || newThread(current.range, next, current.kind);
        showThread(nextThread, dialog.dataset.passagePresentation === "inline" && !nextThread.messages.length);
      } else {
        current.recipient = next;
        showThread(current, dialog.dataset.passagePresentation === "inline");
      }
    });
    dialog.addEventListener("cancel", event => {
      event.preventDefault();
      if (openPicker) closePicker();
      else close();
    });
    document.addEventListener("keydown", event => {
      if (event.key !== "Escape" || !dialog.open || event.defaultPrevented) return;
      event.preventDefault();
      event.stopPropagation();
      if (openPicker) closePicker();
      else close();
    });
    dialog.addEventListener("click", event => {
      if (event.target !== dialog) return;
      const bounds = dialog.getBoundingClientRect();
      if (event.clientX < bounds.left || event.clientX > bounds.right ||
          event.clientY < bounds.top || event.clientY > bounds.bottom) close();
    });
    input.addEventListener("input", () => {
      saveDraft();
      send.disabled = !input.value.trim();
      fitVisibleViewport();
    });
    input.addEventListener("keydown", event => {
      if (event.key !== "Enter" || event.shiftKey || event.isComposing || event.keyCode === 229) return;
      event.preventDefault();
      form.requestSubmit();
    });
    form.addEventListener("submit", event => {
      event.preventDefault();
      sendMessage();
    });
    return { dialog, surface, title, back, thread, anchor, location, quote, log, input, send, recipient, to, recipients, access, model, options, choices, reasoning, segments, download, list };
  }

  function updateModel() {
    const {name, levels} = models[current.model];
    const level = levels[current.level];
    ui.model.replaceChildren(element("span", "passage-model-name", name));
    if (level) ui.model.append(element("span", "passage-model-level", "· " + level));
    ui.model.title = level ? name + " · " + level : name;
    ui.model.setAttribute("aria-label", "Model: " + ui.model.title);
    for (const radio of ui.choices.querySelectorAll("input")) radio.checked = radio.value === current.model;
    ui.reasoning.hidden = !levels.length;
    ui.download.hidden = Boolean(levels.length);
    ui.segments.replaceChildren(...levels.map((text, index) => {
      const label = element("label");
      const radio = element("input");
      radio.type = "radio";
      radio.name = "passage-reasoning";
      radio.checked = index === current.level;
      radio.addEventListener("change", () => {
        current.level = index;
        updateModel();
        closePicker();
      });
      radio.addEventListener("click", () => {
        if (index === current.level && !ui.options.hidden) closePicker();
      });
      label.append(radio, document.createTextNode(text));
      return label;
    }));
  }

  function positionPicker() {
    if (!openPicker) return;
    const {panel} = openPicker;
    const trigger = openPicker.trigger.getBoundingClientRect();
    const view = window.visualViewport;
    const left = view?.offsetLeft ?? 0;
    const top = view?.offsetTop ?? 0;
    const right = left + (view?.width ?? innerWidth);
    const bottom = top + (view?.height ?? innerHeight) - (ui.dialog.querySelector(".page-controls")?.offsetHeight ?? 0);
    const above = trigger.top - top - 12;
    const below = bottom - trigger.bottom - 12;
    panel.style.maxHeight = Math.max(0, above, below) + "px";
    const menu = panel.getBoundingClientRect();
    const recipientMenu = panel === ui.recipients;
    const placeAbove = (above >= menu.height || above >= below) && !(recipientMenu && below >= menu.height);
    const y = placeAbove ? trigger.top - 4 - menu.height : trigger.bottom + 4;
    const x = recipientMenu ? trigger.left : trigger.right - menu.width;
    const rightEdge = recipientMenu ? Math.min(right, ui.dialog.getBoundingClientRect().right) : right;
    panel.style.top = Math.max(top + 8, y) + "px";
    panel.style.left = Math.max(left + 8, Math.min(x, rightEdge - menu.width - 8)) + "px";
  }

  function showPicker(trigger, panel) {
    closePicker(false);
    openPicker = {trigger, panel};
    trigger.setAttribute("aria-expanded", "true");
    panel.hidden = false;
    panel.showPopover();
    positionPicker();
    panel.querySelector(':checked, [aria-checked="true"]').focus({preventScroll: true});
  }

  function closePicker(returnFocus = true) {
    if (!openPicker) return;
    const {trigger, panel} = openPicker;
    openPicker = null;
    trigger.setAttribute("aria-expanded", "false");
    panel.hidePopover();
    panel.hidden = true;
    if (returnFocus) trigger.focus({preventScroll: true});
  }

  // Keep the compact draft by its selection and above a phone's software keyboard.
  function fitVisibleViewport() {
    const view = window.visualViewport;
    const top = view?.offsetTop ?? 0;
    const left = view?.offsetLeft ?? 0;
    const height = view?.height ?? window.innerHeight;
    const width = view?.width ?? document.documentElement.clientWidth;
    const style = ui.dialog.style;
    style.setProperty("--passage-height", height + "px");
    style.setProperty("--passage-top", top + "px");
    if (!current) return;
    const inline = ui.dialog.dataset.passagePresentation === "inline";
    if (inline) style.setProperty("--passage-width", Math.min(420, width - 16) + "px");
    ui.input.style.height = "auto";
    ui.input.style.height = ui.input.scrollHeight + "px";
    if (!inline) {
      positionPicker();
      return;
    }
    const controls = ui.dialog.querySelector(".page-controls");
    const availableHeight = height - (controls?.offsetHeight ?? 0);
    const rects = [...current.range.getClientRects()].filter(rect => rect.height && rect.width && rect.bottom >= top && rect.top <= top + height);
    const first = rects[0] || current.range.getBoundingClientRect();
    const last = rects.at(-1) || first;
    const box = ui.dialog.getBoundingClientRect();
    const below = last.bottom + 8;
    const y = below + box.height <= top + availableHeight - 8 ? below : first.top - 8 - box.height;
    style.setProperty("--passage-left", Math.max(left + 8, Math.min(first.left, left + width - box.width - 8)) + "px");
    style.setProperty("--passage-inline-top", Math.max(top + 8, Math.min(y, top + availableHeight - box.height - 8)) + "px");
    positionPicker();
  }

  function fitPresentation() {
    const {dialog} = ui;
    const navigation = window.PeerSpecNavigation;
    const modal = navigation.phoneWidth.matches;
    const focus = dialog.contains(document.activeElement) ? document.activeElement : null;
    if (dialog.open && dialog.matches(":modal") !== modal) {
      closePicker(false);
      dialog.close();
    }
    navigation.setDiscussion(dialog);
    if (!dialog.open) {
      if (modal) dialog.showModal();
      else dialog.show();
      if (focus?.isConnected) focus.focus({preventScroll: true});
    }
    fitVisibleViewport();
  }

  function present(returnFocus) {
    if (!ui) ui = createDrawer();
    if (typeof returnFocus === "function") restoreFocus = returnFocus;
    if (ui.dialog.open) return;
    // A quick reopen reverses an exit from its current position.
    if (!ui.surface.getAnimations().some(animation => animation.transitionProperty === "translate")) {
      ui.dialog.removeAttribute("data-drawer-visible");
    }
    ui.dialog.inert = false;
    window.addEventListener("resize", fitVisibleViewport);
    window.visualViewport?.addEventListener("resize", fitVisibleViewport);
    window.visualViewport?.addEventListener("scroll", fitVisibleViewport);
    window.PeerSpecNavigation.phoneWidth.addEventListener("change", fitPresentation);
    fitPresentation();
  }

  function revealSurface() {
    const drawer = ui.dialog.dataset.passagePresentation === "drawer";
    if (drawer && !ui.dialog.hasAttribute("data-drawer-visible")) {
      // The same open dialog can change from an inline composer into a drawer.
      // Lay out the new surface at its edge before starting the transition.
      ui.surface.getBoundingClientRect();
    }
    ui.dialog.toggleAttribute("data-drawer-visible", drawer);
  }

  function remember(thread) {
    threads.delete(thread);
    if (thread.messages.length || thread.draft.trim()) threads.add(thread);
  }

  function saveDraft() {
    if (!current || current.draft === ui.input.value) return;
    current.draft = ui.input.value;
    remember(current);
  }

  function highlight(range) {
    if (!window.CSS?.highlights || !window.Highlight) return;
    if (range) CSS.highlights.set("passage-discussion", new Highlight(range));
    else CSS.highlights.delete("passage-discussion");
  }

  function close() {
    if (!ui?.dialog.open) return;
    closePicker(false);
    saveDraft();
    window.PeerSpecPassagePins?.setOpen(null);
    current = null;
    highlight(null);
    window.removeEventListener("resize", fitVisibleViewport);
    window.visualViewport?.removeEventListener("resize", fitVisibleViewport);
    window.visualViewport?.removeEventListener("scroll", fitVisibleViewport);
    window.PeerSpecNavigation.phoneWidth.removeEventListener("change", fitPresentation);
    ui.dialog.close();
    window.PeerSpecNavigation.setDiscussion(null);
    ui.dialog.inert = true;
    const restore = restoreFocus;
    restoreFocus = null;
    restoreTools = null;
    restore?.();
  }

  // Element-boundary selections and native text selections can cover the same characters.
  function textOffset(root, range) {
    const prefix = document.createRange();
    prefix.selectNodeContents(root);
    prefix.setEnd(range.startContainer, range.startOffset);
    return prefix.toString().length;
  }

  function passageLocation(root, range) {
    let heading;
    for (const candidate of root.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
      if (range.intersectsNode(candidate)) {
        heading = candidate;
        break;
      }
      if (candidate.compareDocumentPosition(range.startContainer) & Node.DOCUMENT_POSITION_FOLLOWING) {
        heading = candidate;
      }
    }
    return heading?.textContent.trim() || "Selected passage";
  }

  function findThread(range, recipient) {
    const root = document.querySelector("main");
    const start = textOffset(root, range);
    const quote = range.toString();
    return [...threads].find(item => item.recipient === recipient && item.quote === quote &&
      root.contains(item.range.commonAncestorContainer) && textOffset(root, item.range) === start);
  }

  function registerPin(thread) {
    if (!thread.messages.length) return;
    window.PeerSpecPassagePins?.register({
      thread,
      range: thread.range,
      quote: thread.quote,
      onOpen: () => {
        saveDraft();
        present();
        showThread(thread);
      },
    });
  }

  function newThread(range, recipient, kind) {
    return {
      range: range.cloneRange(), quote: range.toString(), kind, location: passageLocation(document.querySelector("main"), range),
      recipient, model: "duck", level: 0, draft: "", messages: [],
    };
  }

  function open({ range, recipient, returnFocus, kind = "selection" }) {
    if (!range || range.collapsed || !document.querySelector("main")?.contains(range.commonAncestorContainer)) return false;
    if (recipient !== "Chat" && recipient !== "Your agent") return false;
    const quote = range.toString();
    if (!quote.trim()) return false;
    saveDraft();
    const thread = findThread(range, recipient) || newThread(range, recipient, kind);
    present(returnFocus);
    showThread(thread, !thread.messages.length);
    return true;
  }

  function showThread(thread, inline = false) {
    closePicker(false);
    current = thread;
    registerPin(thread);
    window.PeerSpecPassagePins?.setOpen(!inline && thread.messages.length ? thread : null);
    ui.dialog.dataset.passageView = "thread";
    ui.dialog.dataset.passagePresentation = inline ? "inline" : "drawer";
    ui.title.textContent = inline ? "New discussion" : "Discussions";
    ui.list.hidden = true;
    ui.thread.hidden = false;
    ui.back.hidden = inline;
    ui.location.textContent = inline ? thread.kind : thread.location;
    ui.anchor.disabled = inline;
    ui.anchor.title = inline ? "" : "Show in page";
    ui.quote.textContent = thread.quote;
    ui.recipient.textContent = thread.recipient;
    ui.to.setAttribute("aria-label", "To: " + thread.recipient);
    for (const item of ui.recipients.querySelectorAll("button")) {
      item.setAttribute("aria-checked", String(item.value === thread.recipient));
    }
    ui.model.hidden = thread.recipient !== "Your agent";
    ui.access.hidden = ui.model.hidden;
    ui.input.placeholder = inline ? "Comment, or ask the agent about this " + thread.kind + "…" :
      thread.recipient === "Chat" ? "Note" : "Message";
    updateModel();
    ui.input.value = thread.draft;
    ui.send.disabled = !thread.draft.trim();
    ui.log.replaceChildren(...thread.messages.map(messageElement));
    highlight(thread.range);
    fitVisibleViewport();
    revealSurface();
    ui.input.focus({ preventScroll: true });
    ui.log.scrollTop = ui.log.scrollHeight;
  }

  function messageElement(message) {
    if (message.author === "pending") {
      const status = element("p", "passage-cooking", "Cooking…");
      status.setAttribute("role", "status");
      status.setAttribute("aria-label", "PeerSpec demo is cooking");
      status.dataset.passageAuthor = "pending";
      return status;
    }
    const bubble = element("div", "passage-message");
    bubble.dataset.passageAuthor = message.author;
    bubble.append(element("strong", "passage-author", message.author === "you" ? "You" : "PeerSpec demo · " + models[message.model].name));
    bubble.append(element("p", "", message.text));
    if (message.author === "demo") {
      const link = element("a", "", "Download PeerSpec");
      link.href = "download.html";
      bubble.append(link);
    }
    return bubble;
  }

  // Reserve the model’s place in the transcript before the delay so the user can switch
  // models or reopen the thread while a reply is cooking.
  function queueDemoReply(thread) {
    const model = thread.model;
    if (thread.messages.some(message => message.model === model)) return;
    const sample = { author: "pending", model };
    const index = thread.messages.push(sample) - 1;
    window.setTimeout(() => {
      const greeting = holidayGreeting(new Date());
      const reply = models[model].reply;
      Object.assign(sample, { author: "demo", text: greeting ? greeting + "\n\n" + reply : reply });
      if (current === thread) ui.log.children[index].replaceWith(messageElement(sample));
    }, 1800);
  }

  function sendMessage() {
    if (!current) return;
    const text = ui.input.value.trim();
    if (!text) return;
    const thread = current;
    thread.messages.push({ author: "you", text });
    queueDemoReply(thread);
    thread.draft = "";
    remember(thread);
    registerPin(thread);
    showThread(thread);
  }

  function showThreadList(previous) {
    closePicker(false);
    saveDraft();
    window.PeerSpecPassagePins?.setOpen(null);
    current = null;
    highlight(null);
    ui.dialog.dataset.passageView = "list";
    ui.dialog.dataset.passagePresentation = "drawer";
    ui.title.textContent = "Discussions";
    ui.back.hidden = true;
    ui.thread.hidden = true;
    ui.list.hidden = false;
    ui.list.replaceChildren(phoneActions);
    let focusTarget = ui.title;
    for (const thread of [...threads].reverse()) {
      const row = element("button", "passage-thread-entry");
      row.type = "button";
      const details = thread.draft.trim() ? thread.recipient + " · Draft" : thread.recipient;
      const preview = thread.draft.trim() || thread.messages.findLast(message => message.author === "you").text;
      row.append(element("span", "passage-entry-detail", details),
        element("span", "passage-entry-quote", thread.quote), element("span", "passage-entry-preview", preview));
      row.addEventListener("click", () => showThread(thread));
      ui.list.append(row);
      if (thread === previous) focusTarget = row;
    }
    if (!threads.size) ui.list.append(element("p", "passage-list-empty", "Select a passage on this page to start a discussion."));
    if (restoreTools) {
      const button = element("button", "passage-restore-tools", "Show passage tools");
      button.type = "button";
      button.addEventListener("click", () => {
        const restore = restoreTools;
        close();
        restore();
      });
      ui.list.append(button);
    }
    revealSurface();
    focusTarget.focus({ preventScroll: true });
  }

  function showList(returnFocus, showTools = null) {
    restoreTools = showTools;
    present(returnFocus);
    showThreadList(current);
  }

  window.PeerSpecPassages = {
    open, close, showList, phoneActions,
    get isOpen() { return Boolean(ui?.dialog.open); },
    get hasThreads() { return threads.size > 0; },
  };
})();
