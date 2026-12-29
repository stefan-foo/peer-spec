(function () {
  "use strict";

  const documentRoot = document.getElementById("document");
  // Limits, message names and reference attributes come from protocol.json, which the host supplies as
  // window.peerSpecProtocol (see host-bridge.js).
  const protocol = window.peerSpecProtocol;
  if (!protocol || typeof protocol.limits !== "object" || typeof protocol.references !== "object") {
    throw new Error("The renderer protocol (protocol.json) is unavailable.");
  }
  const limits = protocol.limits;
  const references = protocol.references;
  // Mermaid configuration embedded in a diagram can change security settings or inject document-wide styles
  // (`themeCSS`), so a diagram that carries any is rejected before Mermaid is loaded (REQ-056.3, SCN-174):
  // an `%%{init}%%`, `%%{initialize}%%` or `%%{config}%%` directive anywhere (Mermaid finds directives
  // anywhere in the text), or front matter with anything but a plain one-line `title` or `displayMode`.
  const mermaidDirective = /%%\s*\{\s*(?:init|initialize|config)\b/i;
  const mermaidFrontMatter = /^\s*---[^\S\r\n]*\r?\n([\s\S]*?)\r?\n\s*---[^\S\r\n]*(?:\r?\n|$)/;
  const permittedFrontMatterLine = /^(?:title|displayMode)[^\S\r\n]*:[^\S\r\n]*[^\s{[|>&*!%@`#][^\r\n]*$/;
  function carriesMermaidConfiguration(definition) {
    if (mermaidDirective.test(definition)) return true;
    const frontMatter = mermaidFrontMatter.exec(definition);
    if (!frontMatter) return /^\s*---/.test(definition);
    return frontMatter[1].split(/\r?\n/)
      .some(line => line.trim() !== "" && !permittedFrontMatterLine.test(line));
  }
  // Mermaid is loaded on first use, only for a document that contains a diagram, from the same packaged
  // directory as the other vendored scripts (hosts/tauri.html does not load it).
  const mermaidScriptPath = "vendor/mermaid.js";
  let mermaidLoading = null;
  const maximumDiagrams = limits.maximumDiagrams;
  const maximumDiagramCharacters = limits.maximumDiagramCharacters;
  const maximumInlineSlots = limits.maximumInlineSlots;
  const maximumInlineSlotHeight = limits.maximumInlineSlotHeight;
  const maximumInlineSlotMarkupCharacters = limits.maximumInlineSlotMarkupCharacters;
  const maximumSpanIndex = limits.maximumSpanIndex;
  const identifierPattern = new RegExp(`^[A-Za-z0-9._~-]{1,${limits.maximumIdentifierBytes}}$`);
  // A SHA-256 as 64 lowercase hexadecimal digits: an asset revision, an attachment, an agent or person key pin.
  const digestPattern = /^[a-f0-9]{64}$/;
  const sourceSpanPattern = new RegExp(`^[0-9]{1,${String(maximumSpanIndex).length}}$`);
  // The heading anchor grammar comes from the protocol (`references.anchor`, from the Rust grammar): an offset
  // anchor is the offset prefix and digits, a slug anchor is the slug prefix and slug characters. The slug
  // limit counts Unicode scalar values, so the slug is counted by code point and never by UTF-16 length.
  const escapeRegularExpression = value => value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const anchorOffsetPattern = new RegExp(`^${escapeRegularExpression(references.anchor.offsetPrefix)}[0-9]+$`);
  const anchorSlugPattern = new RegExp(
    `^${escapeRegularExpression(references.anchor.slugPrefix)}(${references.anchor.slugCharacters}+)$`, "u");
  const anchorPattern = {
    test(value) {
      if (typeof value !== "string") {
        return false;
      }
      if (anchorOffsetPattern.test(value)) {
        return true;
      }
      const match = anchorSlugPattern.exec(value);
      return match !== null && Array.from(match[1]).length <= limits.maximumAnchorSlugScalars;
    }
  };
  const referenceText = new TextEncoder();
  const validReferencePath = value => value !== ""
    && referenceText.encode(value).length <= limits.maximumReferencePathBytes
    && !/[\u0000-\u001f\u007f]/.test(value);
  // The external-link grammar of `checked_external_url` (renderer_protocol.rs): a web link names a host and no
  // user information, a mail link an address; neither holds white space, a control character or a backslash.
  // The host checks the link again before it opens anything.
  const externalLinkPattern = new RegExp(
    "^(?:https?://[^\\s\\\\@/?#\\u0000-\\u001f\\u007f-\\u009f]+(?:[/?#][^\\s\\\\\\u0000-\\u001f\\u007f-\\u009f]*)?"
    + "|mailto:[^\\s\\\\?#\\u0000-\\u001f\\u007f-\\u009f][^\\s\\\\\\u0000-\\u001f\\u007f-\\u009f]*)$", "i");
  const validExternalLink = value => referenceText.encode(value).length <= limits.maximumExternalUrlBytes
    && externalLinkPattern.test(value);
  // The attributes Rust puts on images and links in place of URLs, and what each may hold. Anything else
  // that is not a plain in-page anchor is removed by the sanitizer.
  const referenceRules = new Map([
    [references.asset.attribute, { tags: ["img"], valid: validReferencePath }],
    [references.asset.specificationAttribute, { tags: ["img"], valid: value => identifierPattern.test(value) }],
    [references.asset.revisionAttribute, { tags: ["img"], valid: value => digestPattern.test(value) }],
    // A message attachment: an image tile's picture, or a file chip, which carries its digest on the chip itself.
    [references.attachment.attribute, { tags: ["img", "span"], valid: value => digestPattern.test(value) }],
    // The recorded pixel size of an attachment image, "<width>x<height>": it reserves the picture's space.
    [references.attachment.sizeAttribute, { tags: ["img"], valid: value => /^[1-9][0-9]{0,4}x[1-9][0-9]{0,4}$/.test(value) }],
    [references.document.attribute, { tags: ["a"], valid: validReferencePath }],
    [references.document.fragmentAttribute, { tags: ["a"], valid: value => anchorPattern.test(value) }],
    [references.citation.attribute, { tags: ["a"], valid: validReferencePath }],
    [references.citation.lineAttribute, { tags: ["a"], valid: value => /^[1-9][0-9]{0,9}$/.test(value) }],
    [references.external.attribute, { tags: ["a"], valid: validExternalLink }],
    // An agent or person token: what it names and by which key pin. The label is the element's text.
    [references.peerToken.attribute, { tags: ["span"], valid: value => value === "person" }],
    [references.peerToken.pinAttribute, { tags: ["span"], valid: value => digestPattern.test(value) }],
    // A quote card names the message its excerpt came from; a side-chat link names its conversation.
    [references.sourceMessage.attribute, { tags: ["div"], valid: value => identifierPattern.test(value) }],
    [references.sideChat.attribute, { tags: ["span"], valid: value => identifierPattern.test(value) }],
    // An options block of an agent answer (SPEC-034 D10): its kind, each card's position and a card's preview as
    // base64, which stays inert text until the renderer puts it in a sandboxed frame.
    [references.options.attribute, { tags: ["div"], valid: value => value === "single" || value === "multiple" }],
    [references.options.optionAttribute, { tags: ["div"], valid: value => /^[0-9]$/.test(value) && Number(value) < limits.maximumOptions }],
    [references.options.previewAttribute, {
      tags: ["div"],
      valid: value => value.length <= Math.ceil(limits.maximumOptionPreviewBytes / 3) * 4 && /^[A-Za-z0-9+/]*={0,2}$/.test(value)
    }],
    // In a design discussion, the design context the block's previews show in (SPEC-035 T13), as base64 JSON.
    [references.options.contextAttribute, {
      tags: ["div"],
      valid: value => value.length <= Math.ceil(limits.maximumOptionContextBytes / 3) * 4 && /^[A-Za-z0-9+/]*={0,2}$/.test(value)
    }]
  ]);
  const contentDataAttributes = ["data-ps-source", ...referenceRules.keys()];
  const inertContentAttributes = [...contentDataAttributes, "datetime"];
  const appearance = window.matchMedia("(prefers-color-scheme: dark)");
  // A host's explicit theme takes precedence over the system appearance (Tauri Settings).
  function isDarkAppearance() {
    const explicit = document.documentElement.dataset.appearance;
    return explicit === "dark" || (explicit !== "light" && appearance.matches);
  }
  let displayedAppearance = isDarkAppearance();
  let renderGeneration = 0;
  let diagramRenderOrdinal = 0;
  let appearanceGeneration = 0;
  let diagramSources = new WeakMap();
  let renderedMarkup = null;
  let renderedSourceBlocks = [];
  let sourceGeneration = "";
  let placementSequence = 0;
  let renderedDiscussionMarkers = {};
  const discussionMarkerGroups = new WeakMap();
  let focusedDiscussionMarkerID = null;
  let reservesDiscussionScrollSpace = true;
  let restingDiscussionPadding = 0;
  let placementAnimationFrame = null;
  let inlineSlotDefinitions = [];
  let inlineSlotsGeneration = "";
  let inlineSlotAnimationFrame = null;
  let inlineSlotSyncGeneration = 0;
  // Tracks only renderer-owned display markup. It lets native height measurements
  // update their reservation without rebuilding message DOM or Mermaid diagrams.
  const renderedInlineSlotMarkup = new Map();

  if (!documentRoot || typeof DOMPurify === "undefined") {
    throw new Error("Packaged renderer dependencies are unavailable.");
  }

  // The reader's viewport. By default the window scrolls the document. A host that owns scrolling sizes the
  // frame to the document and supplies peerSpecHost.viewport (see host-bridge.js): the frame then never
  // scrolls vertically, client rectangles are document coordinates, and the viewport's offset and height are
  // the host's. Every scroll the renderer makes goes through these functions.
  const hostViewport = window.peerSpecHost && window.peerSpecHost.viewport ? window.peerSpecHost.viewport : null;
  function viewportOffset() {
    return hostViewport ? hostViewport.offset() : { x: window.scrollX, y: window.scrollY };
  }
  function viewportHeight() {
    return hostViewport ? hostViewport.height() : window.innerHeight;
  }
  // A client y coordinate, measured from the top of the reader's viewport instead of the frame's.
  function viewportY(clientY) {
    return hostViewport ? clientY + window.scrollY - hostViewport.offset().y : clientY;
  }
  function scrollViewportTo(x, y) {
    if (hostViewport) hostViewport.scrollTo(x, y);
    else window.scrollTo(x, y);
  }
  // Brings an element to the top of the reader's viewport, or `lead` pixels below it.
  function revealAtTop(element, lead = 0) {
    if (hostViewport || lead > 0) {
      scrollViewportTo(viewportOffset().x, Math.max(0, element.getBoundingClientRect().top + window.scrollY - lead));
    } else {
      element.scrollIntoView({ block: "start", inline: "nearest" });
    }
  }

  DOMPurify.addHook("uponSanitizeAttribute", function (node, data) {
    const tag = node.nodeName.toLowerCase();
    const attribute = data.attrName.toLowerCase();
    const reference = referenceRules.get(attribute);
    if (reference) {
      data.keepAttr = reference.tags.includes(tag) && reference.valid(data.attrValue);
      return;
    }
    // Content never carries a source: images arrive as references and the host maps them to one.
    if (attribute === "src") {
      data.keepAttr = false;
      return;
    }
    if (attribute === "href") {
      data.keepAttr = tag === "a" && data.attrValue.startsWith("#");
      return;
    }
    if (attribute.startsWith("on")) {
      data.keepAttr = false;
    }
  });

  function configureMermaid() {
    const configuration = {
      startOnLoad: false,
      securityLevel: "strict",
      htmlLabels: false,
      suppressErrorRendering: true,
      maxTextSize: maximumDiagramCharacters,
      flowchart: { useMaxWidth: true, htmlLabels: false },
      theme: isDarkAppearance() ? "dark" : "base"
    };
    if (!isDarkAppearance()) {
      configuration.themeVariables = {
        background: "#ffffff",
        primaryColor: "#e7f0ff",
        primaryTextColor: "#111827",
        primaryBorderColor: "#2563eb",
        lineColor: "#111827",
        tertiaryColor: "#ffffff",
        fontFamily: "-apple-system, BlinkMacSystemFont, sans-serif"
      };
    }
    window.mermaid.initialize(configuration);
  }

  // Resolves once `window.mermaid` is defined. A failed load is reported by the diagram that needed it and
  // retried by the next one, since nothing else can recover it.
  function loadMermaid() {
    if (window.mermaid !== undefined) return Promise.resolve();
    if (mermaidLoading === null) {
      mermaidLoading = new Promise((resolve, reject) => {
        const script = document.createElement("script");
        script.src = mermaidScriptPath;
        script.addEventListener("load", () => {
          if (window.mermaid !== undefined) resolve();
          else reject(new Error("The packaged Mermaid script did not define Mermaid."));
        });
        script.addEventListener("error", () => reject(new Error("The packaged Mermaid script could not be loaded.")));
        document.head.appendChild(script);
      }).catch(error => {
        mermaidLoading = null;
        throw error;
      });
    }
    return mermaidLoading;
  }

  // Mermaid scopes the rules it generates to the diagram's SVG id. Any other rule in a diagram `<style>`
  // element (an unscoped selector, `@import`, `@font-face`, `@media` or another at-rule) could restyle the
  // document, so only id-scoped style rules are kept, and the element is removed when the SVG has no id
  // (S-05). `@keyframes` stay: they style nothing unless a kept, scoped rule names them. A sibling combinator
  // (`+`, `~`) applied to the compound that names the SVG would select document content beside it, so it is
  // not kept either; after a descendant or child combinator every match lies inside the SVG.
  function scopeDiagramStyles(svg) {
    const styles = svg.querySelectorAll("style");
    if (styles.length === 0) return;
    const scope = svg.id ? "#" + CSS.escape(svg.id) : null;
    const scoped = selector => {
      const part = selector.trim();
      if (scope === null || !part.startsWith(scope)) return false;
      if (part.length > scope.length && !/^[\s>+~.:[]/.test(part.slice(scope.length))) return false;
      // The end of the compound that starts with the SVG's id: the first combinator outside brackets and strings.
      let depth = 0;
      let index = scope.length;
      for (; index < part.length; index++) {
        const character = part[index];
        if (character === "\\") index++;
        else if (character === "\"" || character === "'") {
          for (index++; index < part.length && part[index] !== character; index++) {
            if (part[index] === "\\") index++;
          }
        } else if (character === "[" || character === "(") depth++;
        else if (character === "]" || character === ")") depth--;
        else if (depth === 0 && /[\s>+~]/.test(character)) break;
      }
      const combinator = part.slice(index).trimStart().charAt(0);
      return combinator !== "+" && combinator !== "~";
    };
    styles.forEach(style => {
      if (scope === null) {
        style.remove();
        return;
      }
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(style.textContent);
      const kept = Array.from(sheet.cssRules).filter(rule =>
        (rule instanceof CSSStyleRule && rule.selectorText.split(",").every(scoped))
        || rule instanceof CSSKeyframesRule);
      style.textContent = kept.map(rule => rule.cssText).join("\n");
    });
  }

  function sanitizeDocument(markup) {
    return DOMPurify.sanitize(markup, {
      USE_PROFILES: { html: true },
      FORBID_TAGS: ["script", "style", "iframe", "object", "embed", "form", "input", "button", "textarea", "select", "svg", "math", "audio", "video"],
      FORBID_ATTR: ["style", "srcset", "formaction", "download", "target"],
      // Content carries only the data attributes the core emits: source-map spans (validated again natively
      // before they can create a discussion) and the protocol's references (validated by the hook above).
      // Renderer-owned attributes (`data-peer-spec-*`, `data-discussion-marker-id`) are never accepted from
      // content, so content cannot pose as a marker, slot or control (S-06).
      // They are inert text, not URLs, so ALLOWED_URI_REGEXP does not apply to their values. So is a `time`
      // element's `datetime`, the instant a transcript message's hover row words relative to now.
      ALLOW_DATA_ATTR: false,
      ADD_ATTR: inertContentAttributes,
      ADD_URI_SAFE_ATTR: inertContentAttributes,
      SANITIZE_DOM: true,
      ALLOWED_URI_REGEXP: /^#/
    });
  }

  // Shows the name of an attachment image that did not load on its tile, in place of the picture.
  function markAttachmentFailed(image) {
    const tile = image.closest(".attachment-image, .work-look-image");
    if (!tile || tile.classList.contains("is-failed")) return;
    tile.classList.add("is-failed");
    const name = document.createElement("span");
    name.className = "attachment-fallback";
    name.textContent = tile.getAttribute("title") ?? "";
    tile.appendChild(name);
  }

  // Maps the scheme-neutral references Rust emits (images, document links, citations) to the URLs the host
  // serves them from. Run on sanitized markup only; the references were validated by the sanitizer hook.
  function resolveHostReferences(root) {
    const { asset, attachment, document: documentLink, citation, external } = references;
    root.querySelectorAll(`img[${asset.attribute}]`).forEach(image => {
      const specification = image.getAttribute(asset.specificationAttribute);
      const revision = image.getAttribute(asset.revisionAttribute);
      if (specification === null || revision === null) {
        console.error("PeerSpec renderer: an image reference is incomplete and was not resolved.");
        return;
      }
      const url = window.peerSpecHostURL("asset", { specification, path: image.getAttribute(asset.attribute), revision });
      if (url !== null) image.setAttribute("src", url);
    });
    root.querySelectorAll(`img[${attachment.attribute}]`).forEach(image => {
      // The recorded size reserves the picture's space before its bytes arrive.
      const size = /^([0-9]+)x([0-9]+)$/.exec(image.getAttribute(attachment.sizeAttribute) ?? "");
      if (size) {
        image.setAttribute("width", size[1]);
        image.setAttribute("height", size[2]);
      }
      // Transcripts hold many pictures: the browser loads those near the view, off the main thread.
      image.loading = "lazy";
      image.decoding = "async";
      // A tile whose bytes did not arrive (a guest's host offline) shows its name on a neutral tile, not a
      // broken-image icon. This renderer owns the failure (hosts/tauri.js leaves attachment images alone); the
      // listener goes on before the source. The next render of the transcript makes a new image, which tries again.
      image.addEventListener("error", () => markAttachmentFailed(image));
      const url = window.peerSpecHostURL("attachment", { digest: image.getAttribute(attachment.attribute) });
      if (url !== null) image.setAttribute("src", url);
      else markAttachmentFailed(image);
    });
    root.querySelectorAll(`a[${documentLink.attribute}]`).forEach(link => {
      const url = window.peerSpecHostURL("document", {
        path: link.getAttribute(documentLink.attribute),
        fragment: link.getAttribute(documentLink.fragmentAttribute)
      });
      if (url !== null) link.setAttribute("href", url);
    });
    root.querySelectorAll(`a[${citation.attribute}]`).forEach(link => {
      const line = link.getAttribute(citation.lineAttribute);
      if (line === null) {
        console.error("PeerSpec renderer: a citation reference has no line and was not resolved.");
        return;
      }
      const url = window.peerSpecHostURL("citation", { path: link.getAttribute(citation.attribute), line: Number(line) });
      if (url !== null) link.setAttribute("href", url);
    });
    root.querySelectorAll(`a[${external.attribute}]`).forEach(link => {
      const url = window.peerSpecHostURL("external", { url: link.getAttribute(external.attribute) });
      if (url !== null) link.setAttribute("href", url);
    });
  }

  function sanitizeSVG(markup) {
    return DOMPurify.sanitize(markup, {
      USE_PROFILES: { svg: true, svgFilters: true },
      FORBID_TAGS: ["script", "foreignObject"],
      FORBID_ATTR: ["onerror", "onload", "onclick", "onbegin", "onmouseover", "href", "xlink:href"],
      ALLOW_DATA_ATTR: false,
      SANITIZE_DOM: true
    });
  }

  function replaceWithLimitation(code, message, className) {
    const container = document.createElement("aside");
    container.className = className;
    container.setAttribute("role", "note");
    const sourceID = code.parentElement.getAttribute("data-ps-source");
    bindDiagramSelection(container, sourceID);
    if (className === "diagram-error" && sourceSpanPattern.test(sourceID || "")
        && !code.closest(".peer-spec-inline-slot")) {
      const repair = document.createElement("button");
      repair.type = "button";
      repair.className = "diagram-repair-control";
      repair.setAttribute("aria-label", "Fix diagram with agent");
      repair.title = "Fix diagram with agent";
      repair.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14.7 6.3a5 5 0 0 0-6.4 6.4l-5.8 5.8a2 2 0 0 0 2.8 2.8l5.8-5.8a5 5 0 0 0 6.4-6.4l-3.2 3.2-2.6-2.6z"/></svg>';
      repair.addEventListener("click", event => {
        event.stopPropagation();
        window.peerSpecPostToHost("repairDiagram", {
          generation: sourceGeneration,
          sourceSpan: Number(sourceID),
          error: message.slice(0, limits.maximumRepairErrorCharacters)
        });
      });
      container.appendChild(repair);
    }
    const heading = document.createElement("div");
    heading.className = "diagram-notice-title";
    heading.innerHTML = '<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="9" fill="currentColor"/><path d="M10 5v6m0 3v.1" stroke="Canvas" stroke-width="2" stroke-linecap="round"/></svg>';
    const title = document.createElement("span");
    title.textContent = className === "diagram-error" ? "Diagram unavailable" : "Diagram preview limited";
    heading.appendChild(title);
    const explanation = document.createElement("p");
    explanation.textContent = message;
    const source = document.createElement("pre");
    const sourceCode = document.createElement("code");
    sourceCode.textContent = code.textContent;
    source.appendChild(sourceCode);
    container.append(heading, explanation, source);
    code.parentElement.replaceWith(container);
    invalidateSourceElementsUnder(container);
  }

  // Mermaid embeds theme colors in SVG. Only that SVG needs replacement when appearance changes.
  async function themedDiagramSVG(definition) {
    for (;;) {
      const dark = isDarkAppearance();
      await loadMermaid();
      configureMermaid();
      const result = await window.mermaid.render("peer-spec-diagram-" + (++diagramRenderOrdinal), definition);
      if (dark !== isDarkAppearance()) continue;
      const template = document.createElement("template");
      template.innerHTML = sanitizeSVG(result.svg);
      const svg = template.content.querySelector("svg");
      if (!svg) throw new Error("The generated diagram did not contain a safe SVG.");
      scopeDiagramStyles(svg);
      return { svg, appearance: dark ? "dark" : "light" };
    }
  }

  async function refreshDiagramAppearance() {
    const requestedAppearance = ++appearanceGeneration;
    const generation = renderGeneration;
    for (const container of documentRoot.querySelectorAll(".mermaid-diagram")) {
      const definition = diagramSources.get(container);
      if (definition === undefined) continue;
      try {
        const result = await themedDiagramSVG(definition);
        if (generation !== renderGeneration || requestedAppearance !== appearanceGeneration) return;
        if (!container.isConnected) continue;
        // Keep the viewport, canvas transform, pan listeners and surrounding source nodes.
        container.querySelector("svg").replaceWith(result.svg);
        container.dataset.peerSpecAppearance = result.appearance;
      } catch (error) {
        if (generation !== renderGeneration || requestedAppearance !== appearanceGeneration) return;
        container.title = "Diagram appearance could not update: " + String(error.message || error);
      }
    }
  }

  // Document diagrams Mermaid rendered, as sanitized and scoped SVG, by appearance and definition, least
  // recently used first. Rendering a document again (a change on disk, a marker refresh, returning to it)
  // copies each diagram it rendered before instead of running Mermaid again, which costs about 0.1 s a diagram.
  // A copy keeps the id it was rendered with, so a document render takes each entry at most once (a second equal
  // diagram renders anew); the document that showed the original is replaced before the copy is shown, and
  // inline slots neither take nor add entries, so ids stay unique.
  const maximumCachedDiagrams = 64;
  const cachedDiagrams = new Map();
  function diagramCacheKey(definition, diagramAppearance) {
    return `${diagramAppearance}\n${definition}`;
  }
  function cacheDiagram(definition, result) {
    const key = diagramCacheKey(definition, result.appearance);
    cachedDiagrams.delete(key);
    cachedDiagrams.set(key, result.svg.cloneNode(true));
    while (cachedDiagrams.size > maximumCachedDiagrams) cachedDiagrams.delete(cachedDiagrams.keys().next().value);
  }
  function cachedDiagramSVG(definition, taken) {
    const current = isDarkAppearance() ? "dark" : "light";
    const key = diagramCacheKey(definition, current);
    const svg = cachedDiagrams.get(key);
    if (!svg || taken.has(key)) return null;
    taken.add(key);
    cachedDiagrams.delete(key);
    cachedDiagrams.set(key, svg);
    return { svg: svg.cloneNode(true), appearance: current };
  }

  // `takenDiagrams` is given for a document render only: the cache entries this render already took.
  async function renderDiagram(code, index, generation, diagramID, pendingViewports, takenDiagrams) {
    const definition = code.textContent;
    if (definition.length > maximumDiagramCharacters) {
      replaceWithLimitation(code, `This Mermaid diagram exceeds the ${maximumDiagramCharacters.toLocaleString("en-US")} character renderer limit.`, "diagram-limit");
      return;
    }
    if (carriesMermaidConfiguration(definition)) {
      replaceWithLimitation(code, "Mermaid configuration directives are not supported. The source remains visible below.", "diagram-error");
      return;
    }
    const container = document.createElement("div");
    container.className = "mermaid-diagram";
    bindDiagramSelection(container, code.parentElement.getAttribute("data-ps-source"));
    container.setAttribute("role", "img");
    container.setAttribute("aria-label", "Mermaid diagram");
    try {
      let result = takenDiagrams ? cachedDiagramSVG(definition, takenDiagrams) : null;
      if (result === null) {
        result = await themedDiagramSVG(definition);
        if (takenDiagrams) cacheDiagram(definition, result);
      }
      if (generation !== renderGeneration) {
        return;
      }
      container.appendChild(result.svg);
      container.dataset.peerSpecAppearance = result.appearance;
      diagramSources.set(container, definition);
      code.parentElement.replaceWith(container);
      invalidateSourceElementsUnder(container);
      if (pendingViewports) {
        pendingViewports.push({ container, diagramID, definition });
      } else if (!window.peerSpecDiagramViewports.install(container, diagramID, definition, sourceGeneration)) {
        container.title = "Diagram zoom is unavailable because its rendered dimensions are missing.";
      }
    } catch (error) {
      if (generation !== renderGeneration) {
        return;
      }
      replaceWithLimitation(
        code,
        "Mermaid could not render this diagram: " + String(error && error.message ? error.message : error),
        "diagram-error"
      );
    }
  }

  async function renderDiagramsIn(root, generation, pendingViewports, takenDiagrams) {
    const diagrams = Array.from(root.querySelectorAll("pre > code.language-mermaid"));
    for (let index = 0; index < diagrams.length; index += 1) {
      if (generation !== renderGeneration) {
        return;
      }
      if (index >= maximumDiagrams) {
        replaceWithLimitation(
          diagrams[index],
          `Only the first ${maximumDiagrams} Mermaid diagrams are rendered. This source remains available.`,
          "diagram-limit"
        );
        continue;
      }
      const owner = root === documentRoot || pendingViewports ? "document" : `slot:${root.dataset.peerSpecInlineSlotId}`;
      await renderDiagram(diagrams[index], index, generation, `${owner}:${index}`, pendingViewports, takenDiagrams);
    }
  }

  function highlightSwift(root) {
    if (typeof hljs === "undefined") {
      return;
    }
    root.querySelectorAll("pre > code.language-swift").forEach(function (code) {
      hljs.highlightElement(code);
    });
  }

  // These keys describe presentation only. Native source maps remain the authority for actions.
  function readingBlockKey(block) {
    const copy = block.cloneNode(true);
    copy.removeAttribute("data-ps-source");
    copy.querySelectorAll("[data-ps-source]").forEach(node => node.removeAttribute("data-ps-source"));
    return copy.outerHTML;
  }

  function captureRefreshPosition() {
    const blocks = renderedSourceBlocks.map(block => ({
      key: block.key, top: viewportY(block.node.getBoundingClientRect().top),
      bottom: viewportY(block.node.getBoundingClientRect().bottom)
    }));
    // Prefer the visible passage, then the next unchanged block, then a preceding block.
    const following = blocks.filter(block => block.bottom > 0);
    const preceding = blocks.filter(block => block.bottom <= 0).reverse();
    const counts = new Map();
    blocks.forEach(block => counts.set(block.key, (counts.get(block.key) || 0) + 1));
    const { x, y } = viewportOffset();
    return { x, y, blocks: following.concat(preceding).filter(block => counts.get(block.key) === 1) };
  }

  function restoreRefreshPosition(position) {
    const matches = new Map();
    renderedSourceBlocks.forEach(block => {
      const entries = matches.get(block.key) || [];
      entries.push(block.node);
      matches.set(block.key, entries);
    });
    for (const block of position.blocks) {
      const nodes = matches.get(block.key);
      if (nodes?.length !== 1) continue;
      scrollViewportTo(position.x, viewportOffset().y + viewportY(nodes[0].getBoundingClientRect().top) - block.top);
      return;
    }
    scrollViewportTo(position.x, position.y);
  }

  // --- Copy controls --------------------------------------------------------------------------------------------
  // Every rendered code block (`pre > code`) gets a Copy button in its upper right, and every message of a
  // discussion transcript one in its hover row (`.discussion-message-actions`, which the transcript markup emits
  // with the message's time). Content cannot carry buttons (the sanitizer forbids them), so the renderer adds
  // these to sanitized markup. The renderer never writes the clipboard: it asks the host (copyCode, or
  // copyMessage, because only the host has a message's text as its author wrote it), and the host answers with
  // peerSpecCopyFinished. Only then does the button show a check, or say that copying failed, for a moment. The buttons
  // hold no text nodes (their states are drawn by CSS), so a block's text, source offsets and find stay as rendered.
  // A code block with its Copy is marked `data-peer-spec-copyable` (renderer-owned, so content cannot pose as one),
  // which reader.css lays out.
  const copyStateMilliseconds = 1500;
  const pendingCopies = new Map();
  let copySequence = 0;

  // Phosphor "Copy" and "Check" (regular weight, 256-unit grid), the glyph family of the desktop app's icons; each
  // button takes a copy.
  const copyIcon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  copyIcon.setAttribute("viewBox", "0 0 256 256");
  copyIcon.setAttribute("aria-hidden", "true");
  copyIcon.innerHTML = '<path class="copy-glyph" d="M216,32H88a8,8,0,0,0-8,8V80H40a8,8,0,0,0-8,8V216a8,8,0,0,0,8,8H168a8,8,0,0,0,8-8V176h40a8,8,0,0,0,8-8V40A8,8,0,0,0,216,32ZM160,208H48V96H160Zm48-48H176V88a8,8,0,0,0-8-8H96V48H208Z"/>'
    + '<path class="copied-glyph" d="M229.66,77.66l-128,128a8,8,0,0,1-11.32,0l-56-56a8,8,0,0,1,11.32-11.32L96,188.69,218.34,66.34a8,8,0,0,1,11.32,11.32Z"/>';

  // The same Phosphor FileText glyph as the desktop app's document icon.
  const instructionsIcon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  instructionsIcon.setAttribute("viewBox", "0 0 256 256");
  instructionsIcon.setAttribute("aria-hidden", "true");
  instructionsIcon.innerHTML = '<path d="M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,51.31,188.69,80H160ZM200,216H56V40h88V88a8,8,0,0,0,8,8h48V216Zm-32-80a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,136Zm0,32a8,8,0,0,1-8,8H96a8,8,0,0,1,0-16h64A8,8,0,0,1,168,168Z"/>';

  // The same Phosphor GitBranch glyph as the desktop app's branch icon.
  const forkIcon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  forkIcon.setAttribute("viewBox", "0 0 256 256");
  forkIcon.setAttribute("aria-hidden", "true");
  forkIcon.innerHTML = '<path d="M232,64a32,32,0,1,0-40,31v17a8,8,0,0,1-8,8H96a23.84,23.84,0,0,0-8,1.38V95a32,32,0,1,0-16,0v66a32,32,0,1,0,16,0V144a8,8,0,0,1,8-8h88a24,24,0,0,0,24-24V95A32.06,32.06,0,0,0,232,64ZM64,64A16,16,0,1,1,80,80,16,16,0,0,1,64,64ZM96,192a16,16,0,1,1-16-16A16,16,0,0,1,96,192ZM200,80a16,16,0,1,1,16-16A16,16,0,0,1,200,80Z"/>';

  function showCopyState(control, label, copied) {
    clearTimeout(control.peerSpecCopyTimer);
    control.dataset.peerSpecCopy = copied ? "copied" : "failed";
    // A copy that worked shows only the check glyph; the words are for assistive technology.
    const state = copied ? "Copied" : "Couldn’t copy";
    control.setAttribute("aria-label", state);
    if (!copied) control.title = state;
    control.peerSpecCopyTimer = setTimeout(() => {
      delete control.dataset.peerSpecCopy;
      control.setAttribute("aria-label", label);
      control.title = label;
    }, copyStateMilliseconds);
  }

  // `request(copyID)` names the message to post, or null when there is nothing the host could copy.
  function copyControl(className, label, request) {
    const control = document.createElement("button");
    control.type = "button";
    control.className = `copy-control ${className}`;
    control.setAttribute("aria-label", label);
    control.title = label;
    control.appendChild(copyIcon.cloneNode(true));
    control.peerSpecCopyLabel = label;
    control.peerSpecCopyRequest = request;
    return control;
  }

  // One listener for every Copy button of the document; each button holds its label and its request.
  documentRoot.addEventListener("click", event => {
    const control = event.target instanceof Element ? event.target.closest(".copy-control") : null;
    if (!control?.peerSpecCopyRequest) return;
    event.preventDefault();
    event.stopPropagation();
    const label = control.peerSpecCopyLabel;
    const copyID = ++copySequence;
    const message = control.peerSpecCopyRequest(copyID);
    if (message === null) {
      showCopyState(control, label, false);
      return;
    }
    pendingCopies.set(copyID, { control, label });
    window.peerSpecPostToHost(message.name, message.payload);
  });

  /// The host's answer to the copyCode or copyMessage request `copyID`: whether its text reached the clipboard.
  window.peerSpecCopyFinished = function (copyID, copied) {
    const pending = pendingCopies.get(copyID);
    if (!pending || typeof copied !== "boolean") return false;
    pendingCopies.delete(copyID);
    showCopyState(pending.control, pending.label, copied);
    return true;
  };

  // The id a transcript message's article names (`message-<id>`), or null when it is not a valid identifier.
  function messageIDOf(article) {
    const messageID = article.id.slice("message-".length);
    return identifierPattern.test(messageID) ? messageID : null;
  }

  function installCopyControls(root) {
    root.querySelectorAll("pre > code").forEach(code => {
      code.parentElement.setAttribute("data-peer-spec-copyable", "");
      code.parentElement.appendChild(copyControl("code-copy-control", "Copy code", copyID => {
        const text = code.textContent;
        if (referenceText.encode(text).length > limits.maximumCopyTextBytes) return null;
        return { name: "copyCode", payload: { generation: sourceGeneration, copyID, text } };
      }));
    });
    root.querySelectorAll(":scope > .discussion-transcript > article.discussion-message[id^='message-']").forEach(message => {
      const actions = message.querySelector(":scope > .discussion-message-actions");
      const messageID = messageIDOf(message);
      if (!actions || messageID === null) return;
      actions.appendChild(copyControl("message-copy-control", "Copy message", copyID =>
        ({ name: "copyMessage", payload: { generation: sourceGeneration, copyID, messageID } })));
      // The host names what else the message offers as a span, whose text labels the button made of it.
      const offer = (selector, icon, name) => {
        const offered = actions.querySelector(`:scope > ${selector}`);
        if (!offered) return;
        const button = document.createElement("button");
        button.type = "button";
        button.className = "message-control";
        button.setAttribute("aria-label", offered.textContent);
        button.title = offered.textContent;
        button.appendChild(icon.cloneNode(true));
        button.addEventListener("click", () => {
          window.peerSpecPostToHost(name, { generation: sourceGeneration, messageID });
        });
        offered.remove();
        actions.appendChild(button);
      };
      offer(".discussion-fork", forkIcon, "forkFromMessage");
      offer(".discussion-instructions", instructionsIcon, "showInstructions");
    });
  }

  // The line after a fork's copied messages ends with the discussion they came from, unless that was deleted.
  function installForkSource(root) {
    const source = root.querySelector(":scope > .discussion-transcript > .discussion-fork-origin > span.discussion-fork-source");
    if (!source) return;
    const button = document.createElement("button");
    button.type = "button";
    button.className = source.className;
    button.title = source.textContent;
    button.append(...source.childNodes);
    button.addEventListener("click", () => {
      window.peerSpecPostToHost("openForkSource", { generation: sourceGeneration });
    });
    source.replaceWith(button);
  }

  // --- Suggested replies ----------------------------------------------------------------------------------------
  // The host emits an own-agent answer's suggested replies as `span.discussion-suggested-reply` in the bubble's
  // `div.discussion-suggested-replies` (SPEC-026 D15). Content carries no buttons, so the renderer makes them; a click
  // posts sendSuggestedReply with the answer and the reply's position, and the buttons stay disabled until the host
  // renders again (the host marks the list `is-sending` while its send runs). The host decides whether the reply is
  // still offered.
  function installSuggestedReplies(root) {
    root.querySelectorAll(":scope > .discussion-transcript > article.discussion-message[id^='message-'] > .discussion-bubble > div.discussion-suggested-replies").forEach(list => {
      const messageID = messageIDOf(list.closest("article"));
      if (messageID === null) {
        list.remove();
        return;
      }
      const sending = list.classList.contains("is-sending");
      list.querySelectorAll(":scope > span.discussion-suggested-reply").forEach((span, index) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "discussion-suggested-reply";
        button.textContent = span.textContent;
        button.disabled = sending;
        button.peerSpecSuggestedReply = { messageID, index };
        span.replaceWith(button);
      });
    });
  }

  documentRoot.addEventListener("click", event => {
    const button = event.target instanceof Element ? event.target.closest("button.discussion-suggested-reply") : null;
    if (!button?.peerSpecSuggestedReply || button.disabled) return;
    event.preventDefault();
    event.stopPropagation();
    button.parentElement.querySelectorAll("button.discussion-suggested-reply").forEach(other => { other.disabled = true; });
    const { messageID, index } = button.peerSpecSuggestedReply;
    window.peerSpecPostToHost("sendSuggestedReply", { generation: sourceGeneration, messageID, index });
  });

  // --- Message attachments ---------------------------------------------------------------------------------------
  // A message's attachments (`div.discussion-attachments` before its bubble) are images (`span.attachment-image`
  // holding an `img` with the digest reference) and file chips (`span.attachment-file` carrying the digest). Content
  // carries no buttons, so the renderer makes each a real button; a click, or Enter or Space, posts openAttachment
  // with the message and the digest, and the host decides what to open: the preview for an image, the default
  // application for a file. Only elements that are direct children of the message's attachment block count, so
  // message text cannot pose as one. The file glyph is Phosphor's File, filled in here because content carries no SVG.
  const fileIcon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  fileIcon.setAttribute("viewBox", "0 0 256 256");
  fileIcon.setAttribute("aria-hidden", "true");
  fileIcon.innerHTML = '<path d="M213.66,82.34l-56-56A8,8,0,0,0,152,24H56A16,16,0,0,0,40,40V216a16,16,0,0,0,16,16H200a16,16,0,0,0,16-16V88A8,8,0,0,0,213.66,82.34ZM160,51.31,188.69,80H160ZM200,216H56V40h88V88a8,8,0,0,0,8,8h48V216Z"/>';

  function installAttachments(root) {
    const attribute = references.attachment.attribute;
    root.querySelectorAll(":scope > .discussion-transcript > article.discussion-message[id^='message-']").forEach(message => {
      const messageID = messageIDOf(message);
      if (messageID === null) return;
      message.querySelectorAll(":scope > .discussion-attachments :is(.attachment-image, .attachment-file)").forEach(item => {
        // A tile's digest is its picture's; a file chip carries its own.
        const digest = (item.querySelector(`img[${attribute}]`) ?? item).getAttribute(attribute);
        if (digest === null) return;
        const button = document.createElement("button");
        button.type = "button";
        button.className = item.className;
        button.setAttribute("aria-label", item.getAttribute("aria-label") ?? "");
        button.title = item.title;
        button.append(...item.childNodes);
        button.querySelector(":scope > .attachment-glyph")?.appendChild(fileIcon.cloneNode(true));
        button.peerSpecAttachment = { messageID, digest };
        item.replaceWith(button);
      });
    });
  }

  // The picture an agent looked at (SPEC-035 D7) is a thumbnail in its settled work steps (`li.work-look`, holding
  // `span.work-look-image` with an `img` carrying the digest reference). It opens like a message's image: the button
  // posts openAttachment with the message the work belongs to. A running turn's live steps carry no references, so
  // only steps of a message with an id count.
  function installLookPictures(message, work) {
    const messageID = messageIDOf(message);
    if (messageID === null || work.matches(".is-running")) return;
    const attribute = references.attachment.attribute;
    work.querySelectorAll("li.work-look > span.work-look-image").forEach(item => {
      const digest = item.querySelector(`:scope > img[${attribute}]`)?.getAttribute(attribute) ?? null;
      if (digest === null) return;
      const button = document.createElement("button");
      button.type = "button";
      button.className = item.className;
      button.setAttribute("aria-label", item.getAttribute("aria-label") ?? "");
      button.title = item.title;
      button.append(...item.childNodes);
      button.peerSpecAttachment = { messageID, digest };
      item.replaceWith(button);
    });
  }

  documentRoot.addEventListener("click", event => {
    const button = event.target instanceof Element ? event.target.closest("button.attachment-image, button.attachment-file, button.work-look-image") : null;
    if (!button?.peerSpecAttachment) return;
    event.preventDefault();
    event.stopPropagation();
    window.peerSpecPostToHost("openAttachment", { generation: sourceGeneration, ...button.peerSpecAttachment });
  });

  // --- Excerpt replies and side chats ----------------------------------------------------------------------------
  // A message that replies to excerpts (SPEC-033) leads its text with one quote card per excerpt and the person's note
  // (`.discussion-excerpt-replies` in the message body). A card carries the id of the message it was taken from
  // (`data-ps-source-message`), which is always in this transcript, so the renderer shows it itself: the message a third
  // of the way down the view, with the excerpt (or, when it is no longer found there, the whole message) briefly
  // highlighted. A card whose source was withdrawn carries no id and is not a control. The parent of side chats ends
  // its body with one link per side chat (`span.discussion-side-chat`, `data-ps-side-chat` holds the conversation);
  // links past the third wait in a native disclosure. Content carries no buttons, so the renderer makes them, and only
  // of the direct structure the host emits, so message text cannot pose as one.
  const messageBodyPath = ":scope > .discussion-transcript > article.discussion-message[id^='message-'] > .discussion-bubble > .discussion-message-body";
  const quoteCardSelector = `${messageBodyPath} > .discussion-excerpt-replies > .discussion-excerpt-reply > div.discussion-quote-card[${references.sourceMessage.attribute}]`;
  const sideChatLinkSelector = `${messageBodyPath} > .discussion-side-chats span.discussion-side-chat[${references.sideChat.attribute}]`;

  function installQuoteCards(root) {
    root.querySelectorAll(quoteCardSelector).forEach(card => {
      const messageID = card.getAttribute(references.sourceMessage.attribute);
      card.setAttribute("role", "button");
      card.tabIndex = 0;
      card.title = "Show the quoted message";
      card.peerSpecQuote = { messageID, excerpt: card.querySelector(":scope > .quote-excerpt")?.textContent ?? null };
    });
  }

  function installSideChatLinks(root) {
    root.querySelectorAll(sideChatLinkSelector).forEach(span => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = span.className;
      button.setAttribute("aria-label", span.getAttribute("aria-label") ?? span.textContent);
      button.append(...span.childNodes);
      button.peerSpecSideChat = span.getAttribute(references.sideChat.attribute);
      span.replaceWith(button);
    });
  }

  function revealQuotedMessage(card) {
    const { messageID, excerpt } = card.peerSpecQuote;
    window.peerSpecRevealMessage(messageID, excerpt);
  }

  documentRoot.addEventListener("click", event => {
    const target = event.target instanceof Element ? event.target : event.target.parentElement;
    const card = target?.closest("div.discussion-quote-card");
    if (card?.peerSpecQuote) {
      // A drag that selected text of the card is not a choice of it.
      if (window.getSelection()?.isCollapsed === false) return;
      event.preventDefault();
      revealQuotedMessage(card);
      return;
    }
    const button = target?.closest("button.discussion-side-chat");
    if (!button?.peerSpecSideChat) return;
    event.preventDefault();
    event.stopPropagation();
    window.peerSpecPostToHost("openSideChat", { generation: sourceGeneration, conversationID: button.peerSpecSideChat });
  });

  documentRoot.addEventListener("keydown", event => {
    if ((event.key !== "Enter" && event.key !== " ") || !event.target.peerSpecQuote) return;
    event.preventDefault();
    revealQuotedMessage(event.target);
  });

  // --- Options ----------------------------------------------------------------------------------------------------
  // An agent answer's options block (SPEC-034 D10) arrives as `div.peer-options[data-ps-options]` with one
  // `div.peer-option[data-ps-option]` per card; the core rendered it from the agent's block and marks a made choice
  // (`is-answered`, `is-chosen`). The renderer shows each card's preview in a nested frame with `sandbox=""`: no
  // scripts, forms, popups or navigation, an opaque origin, and the content policy this document passes on (no
  // network, images only from the asset origin); the frame takes no pointer or focus, so the card stays the control.
  // Only the latest message of the transcript, an answer of the person's own agent not yet answered, can be chosen
  // from (what the discussion's second agent wrote or was sent, `is-second`, does not count): a single-choice card sends at once; with `multiple`, cards toggle and Send sends them. "Something else…"
  // asks the host to focus the composer. The host decides again whether the choice is still offered. Arrow keys move
  // between the cards of an open block, Home and End to its first and last; Enter or Space chooses.
  //
  // In a design discussion the block carries the design context (SPEC-035 T13): the design's stylesheet text, the
  // classes of its html and body and the size of the place the request is about. Each preview frame (still
  // `sandbox=""`) then holds the design's styles and the agent's fragment at the place's width, at the place's size
  // plus a margin; the frame keeps that natural size and is scaled down to fit the card, never up. Light or dark
  // comes from the design's own styles. Wide places get one card per row.
  const optionsSelector = `${messageBodyPath} div.peer-options[${references.options.attribute}]`;
  const optionCardSelector = `:scope > .peer-options-cards > div.peer-option[${references.options.optionAttribute}]`;
  // The cards the person toggled in a multiple-choice block, by message, kept through transcript renders.
  const optionSelections = new Map();

  // The margin around a design preview's place, in the design's CSS pixels; and the tallest a scaled preview shows.
  const designPreviewMargin = 16;
  const designPreviewMaximumHeight = 320;
  // A design preview wider than this (with its margin) takes a row of its own.
  const designPreviewWideWidth = 280;

  function decodedBase64(encoded) {
    try {
      return new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(atob(encoded), character => character.charCodeAt(0)));
    } catch {
      return null;
    }
  }

  // The design context of a block, or null when it has none or it does not hold what the core writes.
  function optionsContext(block) {
    const encoded = block.getAttribute(references.options.contextAttribute);
    const text = encoded === null ? null : decodedBase64(encoded);
    if (text === null) return null;
    let context;
    try {
      context = JSON.parse(text);
    } catch {
      return null;
    }
    const size = value => Number.isInteger(value) && value >= 1 && value <= 16384;
    const optionalText = value => value === undefined || typeof value === "string";
    if (context === null || typeof context !== "object" || !size(context.width) || !size(context.height)
      || !optionalText(context.styles) || !optionalText(context.htmlClass) || !optionalText(context.bodyClass)) {
      return null;
    }
    return context;
  }

  function escapedAttribute(value) {
    return value.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  function optionPreviewDocument(html, context) {
    if (context) {
      const classes = value => (value ? ` class="${escapedAttribute(value)}"` : "");
      // The design's own styles first; then only what places the fragment, so the design's body layout cannot move it.
      return `<!doctype html><html${classes(context.htmlClass)}><head><meta charset="utf-8">`
        + `<style>${(context.styles ?? "").replace(/<\//g, "<\\/")}</style>`
        + "<style>html,body{margin:0!important;padding:0!important;width:auto!important;height:auto!important;"
        + "min-height:0!important;max-width:none!important;overflow:hidden!important}body{display:block!important}</style></head>"
        + `<body${classes(context.bodyClass)}><div style="box-sizing:border-box;display:flex;align-items:center;`
        + `justify-content:center;width:100vw;height:100vh;padding:${designPreviewMargin}px">`
        + `<div style="flex:none;width:${context.width}px;max-width:100%">${html}</div></div></body></html>`;
    }
    const scheme = isDarkAppearance() ? "dark" : "light";
    return `<!doctype html><html style="color-scheme:${scheme}"><head><meta charset="utf-8">`
      + "<style>html,body{margin:0;height:100%;overflow:hidden;background:transparent}"
      + "body{display:grid;place-items:center;font:13px/1.4 system-ui,sans-serif}</style></head>"
      + `<body>${html}</body></html>`;
  }

  // A design preview's frame at its natural size, in a stage the frame is scaled to fit.
  const designPreviewStages = typeof ResizeObserver === "function"
    ? new ResizeObserver(entries => entries.forEach(entry => fitDesignPreview(entry.target)))
    : null;

  function fitDesignPreview(stage) {
    const frame = stage.firstElementChild;
    const { width, height } = stage.peerSpecPreviewSize;
    const available = stage.clientWidth;
    if (!frame || available <= 0) return;
    const scale = Math.min(1, available / width, designPreviewMaximumHeight / height);
    frame.style.transform = `scale(${scale})`;
    frame.style.marginLeft = `${Math.max(0, (available - width * scale) / 2)}px`;
    stage.style.height = `${Math.ceil(height * scale)}px`;
  }

  function optionPreview(encoded, context) {
    const html = decodedBase64(encoded);
    if (html === null) return null;
    const frame = document.createElement("iframe");
    frame.className = "peer-option-preview";
    frame.setAttribute("sandbox", "");
    frame.setAttribute("loading", "lazy");
    frame.setAttribute("aria-hidden", "true");
    frame.tabIndex = -1;
    frame.srcdoc = optionPreviewDocument(html, context);
    frame.peerSpecPreviewHtml = html;
    frame.peerSpecPreviewContext = context;
    if (!context) return frame;
    const width = context.width + 2 * designPreviewMargin;
    const height = context.height + 2 * designPreviewMargin;
    frame.style.width = `${width}px`;
    frame.style.height = `${height}px`;
    const stage = document.createElement("div");
    stage.className = "peer-option-stage";
    stage.peerSpecPreviewSize = { width, height };
    stage.appendChild(frame);
    return stage;
  }

  function optionsButton(className, label) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = className;
    button.textContent = label;
    return button;
  }

  function installOptions(root) {
    const messages = root.querySelectorAll(":scope > .discussion-transcript > article.discussion-message[id^='message-']:not(.is-second)");
    const latest = messages[messages.length - 1] ?? null;
    root.querySelectorAll(optionsSelector).forEach(block => {
      const article = block.closest("article.discussion-message");
      const messageID = messageIDOf(article);
      const multiple = block.getAttribute(references.options.attribute) === "multiple";
      const cards = Array.from(block.querySelectorAll(optionCardSelector));
      const context = optionsContext(block);
      if (context) {
        block.classList.add("is-designed");
        block.classList.toggle("is-wide", context.width + 2 * designPreviewMargin > designPreviewWideWidth);
      }
      cards.forEach(card => {
        const encoded = card.getAttribute(references.options.previewAttribute);
        const preview = encoded === null ? null : optionPreview(encoded, context);
        if (!preview) return;
        card.prepend(preview);
        if (preview.classList.contains("peer-option-stage")) {
          fitDesignPreview(preview);
          designPreviewStages?.observe(preview);
        }
      });
      const open = messageID !== null && article === latest && article.matches(".is-agent.is-own:not(.is-app)")
        && !block.classList.contains("is-answered");
      if (!open) return;
      block.classList.add("is-open");
      const selected = multiple ? (optionSelections.get(messageID) ?? new Set()) : null;
      if (selected) optionSelections.set(messageID, selected);
      const group = block.querySelector(":scope > .peer-options-cards");
      group.setAttribute("role", "group");
      const question = block.querySelector(":scope > .peer-options-question");
      group.setAttribute("aria-label", question?.textContent ?? "Options");
      cards.forEach(card => {
        const index = Number(card.getAttribute(references.options.optionAttribute));
        card.tabIndex = 0;
        card.setAttribute("role", multiple ? "checkbox" : "button");
        if (selected) {
          card.setAttribute("aria-checked", String(selected.has(index)));
          card.classList.toggle("is-selected", selected.has(index));
        }
        card.peerSpecOption = { messageID, index, block };
      });
      const actions = document.createElement("div");
      actions.className = "peer-options-actions";
      const other = optionsButton("peer-options-other", "Something else…");
      other.peerSpecOptions = { messageID, block };
      actions.appendChild(other);
      if (multiple) {
        const send = optionsButton("peer-options-send", "Send");
        send.hidden = selected.size === 0;
        send.peerSpecOptions = { messageID, block };
        actions.appendChild(send);
      }
      block.appendChild(actions);
    });
  }

  function sendOptions(block, messageID, indices) {
    block.classList.remove("is-open");
    block.classList.add("is-sending");
    block.querySelectorAll("div.peer-option[tabindex]").forEach(card => {
      card.removeAttribute("tabindex");
      card.setAttribute("aria-disabled", "true");
    });
    block.querySelectorAll(".peer-options-actions > button").forEach(button => { button.disabled = true; });
    optionSelections.delete(messageID);
    window.peerSpecPostToHost("chooseOptions", { generation: sourceGeneration, messageID, indices });
  }

  function chooseOption(card) {
    const { messageID, index, block } = card.peerSpecOption;
    if (!block.classList.contains("is-open")) return;
    const selected = optionSelections.get(messageID);
    if (!selected) {
      card.classList.add("is-chosen");
      sendOptions(block, messageID, [index]);
      return;
    }
    if (selected.has(index)) selected.delete(index);
    else selected.add(index);
    card.classList.toggle("is-selected", selected.has(index));
    card.setAttribute("aria-checked", String(selected.has(index)));
    const send = block.querySelector(":scope > .peer-options-actions > .peer-options-send");
    if (send) send.hidden = selected.size === 0;
  }

  documentRoot.addEventListener("click", event => {
    const target = event.target instanceof Element ? event.target : null;
    const card = target?.closest("div.peer-option");
    if (card?.peerSpecOption) {
      // A drag that selected a card's text is not a choice of it.
      if (window.getSelection()?.isCollapsed === false) return;
      event.preventDefault();
      chooseOption(card);
      return;
    }
    const button = target?.closest(".peer-options-actions > button");
    if (!button?.peerSpecOptions || button.disabled) return;
    event.preventDefault();
    event.stopPropagation();
    const { messageID, block } = button.peerSpecOptions;
    if (button.classList.contains("peer-options-other")) {
      window.peerSpecPostToHost("chooseOtherOption", { generation: sourceGeneration, messageID });
      return;
    }
    const selected = optionSelections.get(messageID);
    if (selected && selected.size > 0) {
      block.querySelectorAll("div.peer-option.is-selected").forEach(chosen => chosen.classList.add("is-chosen"));
      sendOptions(block, messageID, Array.from(selected).sort((a, b) => a - b));
    }
  });

  const optionMoves = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

  documentRoot.addEventListener("keydown", event => {
    const card = event.target;
    if (!card.peerSpecOption || card.getAttribute("tabindex") === null || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      event.stopPropagation();
      chooseOption(card);
      return;
    }
    const cards = Array.from(card.peerSpecOption.block.querySelectorAll("div.peer-option[tabindex]"));
    const at = cards.indexOf(card);
    let next = null;
    if (event.key in optionMoves) next = cards[Math.min(cards.length - 1, Math.max(0, at + optionMoves[event.key]))];
    else if (event.key === "Home") next = cards[0];
    else if (event.key === "End") next = cards[cards.length - 1];
    if (!next) return;
    event.preventDefault();
    event.stopPropagation();
    next.focus();
  });

  // --- Message selection ----------------------------------------------------------------------------------------
  // A selection inside the body of one posted message of a transcript can be replied to or started a side chat from
  // (SPEC-033): the renderer reports it as messageSelection and the host shows the bar. The range must lie in one
  // message's body (`article.discussion-message[id^='message-']`; a running turn has no such id) and touch neither the
  // reported activity nor the quote cards and side-chat links, which are not what the message says. The agent's
  // commentary between its activity is what it said, so it can be quoted like the answer. The excerpt is the
  // range's text with white space collapsed; one over the limit is reported as too long, without text. Nulls clear.
  // A render keeps a selection that its message still shows as it was (a streamed update elsewhere in the transcript).
  // A scroll or a layout change reports the selection again, so the bar follows it.
  const unquotableInMessage = ".discussion-work-summary, .discussion-work > [role='status'], .discussion-work-steps > li:not(.work-commentary), .discussion-work-interim, .discussion-excerpt-replies, .discussion-side-chats, .peer-options-actions";
  const maximumExcerptCharacters = limits.maximumExcerptCharacters;

  function messageArticle(messageID) {
    return documentRoot.querySelector(`:scope > .discussion-transcript > article.discussion-message#${CSS.escape(`message-${messageID}`)}`);
  }

  function messageBodyOf(article) {
    return article.querySelector(":scope > .discussion-bubble > .discussion-message-body");
  }

  // The selection's range, ending with its last selected text: a triple click ends the range at the start of the
  // next block, which may be outside the message although nothing there is selected.
  function selectedTextRange() {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return null;
    const range = selection.getRangeAt(0).cloneRange();
    const { endContainer, endOffset } = range;
    if (endContainer.nodeType === Node.TEXT_NODE && endContainer.data.slice(0, endOffset).trim() !== "") return range;
    // Backwards from the end over the text, without a message's hover row (its time and Copy), which follows its body.
    const walker = document.createTreeWalker(documentRoot, NodeFilter.SHOW_TEXT, {
      acceptNode: node => node.data.trim() === "" || node.parentElement.closest(".discussion-message-actions")
        ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
    });
    walker.currentNode = endContainer.childNodes[endOffset] ?? endContainer;
    const atContainerEnd = endContainer.nodeType === Node.ELEMENT_NODE && endOffset === endContainer.childNodes.length;
    const text = (atContainerEnd ? walker.lastChild() : null) ?? walker.previousNode();
    if (text && range.comparePoint(text, text.length) === 0) range.setEnd(text, text.length);
    return range;
  }

  // The posted message and its body that all of `range` lies in, outside what cannot be quoted; otherwise null.
  function quotableMessage(range) {
    const container = range.commonAncestorContainer;
    const element = container.nodeType === Node.ELEMENT_NODE ? container : container.parentElement;
    const article = element?.closest("article.discussion-message[id^='message-']");
    if (!article || article.parentElement?.parentElement !== documentRoot || messageIDOf(article) === null) return null;
    const body = messageBodyOf(article);
    if (!body?.contains(container)) return null;
    for (const excluded of body.querySelectorAll(unquotableInMessage)) {
      if (range.intersectsNode(excluded)) return null;
    }
    return { messageID: messageIDOf(article), body };
  }

  function currentMessageSelection() {
    const range = selectedTextRange();
    const message = range && quotableMessage(range);
    if (!message) return null;
    const excerpt = range.toString().replace(/\s+/g, " ").trim();
    if (excerpt === "") return null;
    const tooLong = excerpt.length > 2 * maximumExcerptCharacters || Array.from(excerpt).length > maximumExcerptCharacters;
    return {
      messageID: message.messageID,
      excerpt: tooLong ? null : excerpt,
      tooLong,
      geometry: normalizedGeometry(range.getBoundingClientRect())
    };
  }

  let messageSelectionFrame = null;
  let messageSelectionShown = false;
  let postedMessageSelection = "";

  function reportMessageSelection() {
    messageSelectionFrame = null;
    const selected = currentMessageSelection();
    if (selected === null && !messageSelectionShown) return;
    const payload = { generation: sourceGeneration,
      ...(selected ?? { messageID: null, excerpt: null, tooLong: false, geometry: null }) };
    const key = JSON.stringify(payload);
    messageSelectionShown = selected !== null;
    if (key === postedMessageSelection) return;
    postedMessageSelection = key;
    window.peerSpecPostToHost("messageSelection", payload);
  }

  // Debounced to the next animation frame: a drag changes the selection on every pointer move.
  function scheduleMessageSelection() {
    if (messageSelectionFrame === null) messageSelectionFrame = requestAnimationFrame(reportMessageSelection);
  }

  document.addEventListener("selectionchange", scheduleMessageSelection);

  // Where in `body`'s text (its text nodes in order, as Range.toString reads them) the selection starts.
  function captureMessageSelection() {
    const range = selectedTextRange();
    const message = range && quotableMessage(range);
    if (!message) return null;
    const before = document.createRange();
    before.selectNodeContents(message.body);
    before.setEnd(range.startContainer, range.startOffset);
    return { messageID: message.messageID, start: before.toString().length, text: range.toString() };
  }

  function textPosition(body, offset) {
    const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT);
    let remaining = offset;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (remaining <= node.length) return { node, offset: remaining };
      remaining -= node.length;
    }
    return null;
  }

  function restoreMessageSelection(saved) {
    const article = saved ? messageArticle(saved.messageID) : null;
    const body = article ? messageBodyOf(article) : null;
    const start = body ? textPosition(body, saved.start) : null;
    const end = body ? textPosition(body, saved.start + saved.text.length) : null;
    if (!start || !end) return;
    const range = document.createRange();
    range.setStart(start.node, start.offset);
    range.setEnd(end.node, end.offset);
    if (range.toString() !== saved.text) return;
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
    scheduleMessageSelection();
  }

  // --- Agent work -----------------------------------------------------------------------------------------------
  // The owner's timeline stays inline. Group and command disclosures retain their state during
  // bounded updates. A staged structural refresh carries the latest evidence until it is installed.
  const pendingWorkSteps = new WeakMap();
  const openedWorkDisclosures = new Set();
  // A thought's or commentary's text arrives as the Markdown the core rendered (`div.work-text`, SPEC-034 D5): its
  // blocks and inline formatting are display-only too.
  const workStepTags = new Set([
    "LI", "SPAN", "P", "CODE", "SMALL", "DETAILS", "SUMMARY", "PRE",
    "DIV", "STRONG", "EM", "DEL", "UL", "OL", "BLOCKQUOTE", "H1", "H2", "H3", "H4", "H5", "H6", "HR", "BR",
    "TABLE", "THEAD", "TBODY", "TR", "TH", "TD",
    "TIME"
  ]);
  let workClockTimer = null;

  function workClockText(milliseconds) {
    const seconds = Math.floor(Math.max(0, milliseconds) / 1000);
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
  }

  // Ticks once a second while a clock is shown; the timer stops itself when the last one is gone.
  function updateWorkClocks(root) {
    const clocks = root.querySelectorAll("time.discussion-work-clock");
    clocks.forEach(clock => {
      const start = Date.parse(clock.getAttribute("datetime") ?? "");
      if (Number.isFinite(start)) clock.textContent = workClockText(Date.now() - start);
    });
    if (clocks.length > 0 && workClockTimer === null) {
      workClockTimer = setInterval(() => updateWorkClocks(documentRoot), 1000);
    } else if (clocks.length === 0 && workClockTimer !== null) {
      clearInterval(workClockTimer);
      workClockTimer = null;
    }
  }

  function workStepIdentity(step) {
    const identity = Array.from(step.classList).find(name => name.startsWith("work-step-") || name.startsWith("work-group-"));
    if (identity) return identity;
    const header = step.querySelector(":scope > .work-tool > summary") ?? step;
    return `${step.className}\n${header.querySelector(":scope > .work-verb")?.textContent ?? ""}\n${header.querySelector(":scope > code")?.textContent ?? step.querySelector(":scope > .work-tool > pre")?.textContent?.split("\n\n")[0] ?? header.querySelector(":scope > p")?.textContent ?? ""}`;
  }

  function updateWorkText(node, text) {
    const previous = node.nodeValue ?? "";
    if (previous === text) return;
    // Appending a stream chunk keeps a selection in the already displayed text intact.
    if (text.startsWith(previous)) node.appendData(text.slice(previous.length));
    else node.nodeValue = text;
  }

  // Keep matching nodes (including focused summaries and selected, unchanged text) rather than
  // replacing a step when only a command's output or completion notice changed.
  function patchWorkNode(current, next, retainedSteps = null) {
    if (current.nodeType !== next.nodeType || current.nodeName !== next.nodeName) {
      current.replaceWith(next);
      return;
    }
    if (current.nodeType === Node.TEXT_NODE) {
      updateWorkText(current, next.nodeValue ?? "");
      return;
    }
    if (!(current instanceof Element) || !(next instanceof Element)) return;
    for (const attribute of Array.from(current.attributes)) {
      if (current.tagName === "DETAILS" && attribute.name === "open") continue;
      if (!next.hasAttribute(attribute.name)) current.removeAttribute(attribute.name);
    }
    for (const attribute of Array.from(next.attributes)) {
      if (current.tagName === "DETAILS" && attribute.name === "open") continue;
      if (current.getAttribute(attribute.name) !== attribute.value) current.setAttribute(attribute.name, attribute.value);
    }
    if (retainedSteps && current.matches("ol.discussion-work-steps, ol.work-group-steps")) {
      patchWorkList(current, next, retainedSteps);
      return;
    }
    const children = Array.from(next.childNodes);
    children.forEach((child, index) => {
      let existing = current.childNodes[index];
      // A command's completion <small> appears before its <details>. Inserting or removing
      // that notice must not replace the open details or its focused summary.
      if (current.tagName === "LI" && existing && existing.nodeName !== child.nodeName) {
        const matching = Array.from(current.childNodes).slice(index + 1).find(node => node.nodeName === child.nodeName);
        if (matching) {
          while (current.childNodes[index] !== matching) current.childNodes[index].remove();
        } else current.insertBefore(child, existing);
        existing = current.childNodes[index];
      }
      if (existing) patchWorkNode(existing, child, retainedSteps);
      else if (retainedSteps && child instanceof Element) {
        const created = child.cloneNode(false);
        current.appendChild(created);
        patchWorkNode(created, child, retainedSteps);
      } else current.appendChild(child);
    });
    while (current.childNodes.length > children.length) current.lastChild.remove();
  }

  function applyPendingWorkSteps(work) {
    const next = pendingWorkSteps.get(work);
    if (!next) return;
    pendingWorkSteps.delete(work);
    const list = work.querySelector(":scope > .discussion-work-steps");
    if (!list) return;
    const focused = document.activeElement;
    const selection = getSelection();
    const selected = selection && !selection.isCollapsed && work.contains(selection.anchorNode) && work.contains(selection.focusNode)
      ? { anchor: selection.anchorNode, start: selection.anchorOffset, focus: selection.focusNode, end: selection.focusOffset } : null;
    const previousSteps = Array.from(list.querySelectorAll("li"))
      .filter(step => step.parentElement?.matches("ol.discussion-work-steps, ol.work-group-steps"));
    const retainedSteps = new Map(previousSteps
      .filter(step => Array.from(step.classList).some(name => name.startsWith("work-step-") || name.startsWith("work-group-")))
      .map(step => [workStepIdentity(step), step]));
    const expandedSteps = new Set(previousSteps
      .filter(step => step.closest("details.work-group-details")?.open)
      .map(workStepIdentity));
    patchWorkList(list, next, retainedSteps);
    // A split inherits the open group that contained its steps, while existing groups keep their choice.
    list.querySelectorAll("li.work-group").forEach(group => {
      if (!retainedSteps.has(workStepIdentity(group)) && Array.from(group.querySelectorAll(":scope > details.work-group-details > ol.work-group-steps > li")).some(step => expandedSteps.has(workStepIdentity(step)))) {
        group.querySelector(":scope > details.work-group-details").open = true;
      }
    });
    if (focused?.isConnected && work.contains(focused) && focused.matches(".work-tool > summary, .work-group-details > summary") && document.activeElement !== focused) focused.focus({ preventScroll: true });
    if (selected?.anchor.isConnected && selected.focus.isConnected && work.contains(selected.anchor) && work.contains(selected.focus)) {
      const anchorLength = selected.anchor.nodeType === Node.TEXT_NODE ? selected.anchor.length : selected.anchor.childNodes.length;
      const focusLength = selected.focus.nodeType === Node.TEXT_NODE ? selected.focus.length : selected.focus.childNodes.length;
      if (selected.start <= anchorLength && selected.end <= focusLength && (selection.anchorNode !== selected.anchor || selection.anchorOffset !== selected.start || selection.focusNode !== selected.focus || selection.focusOffset !== selected.end))
        selection.setBaseAndExtent(selected.anchor, selected.start, selected.focus, selected.end);
    }
  }

  // Groups can split as late commentary arrives. Move identified steps between lists rather than
  // replacing their command disclosures, so open state, focus and selected metadata survive.
  function patchWorkList(list, next, retainedSteps) {
    const steps = Array.from(next.children);
    steps.forEach((step, index) => {
      const identity = workStepIdentity(step);
      let existing = list.children[index];
      if (!existing || workStepIdentity(existing) !== identity) {
        const matching = retainedSteps.get(identity) ?? Array.from(list.children).slice(index + 1)
          .find(candidate => workStepIdentity(candidate) === identity);
        if (matching) {
          list.insertBefore(matching, existing ?? null);
          existing = matching;
        } else {
          const created = step.cloneNode(false);
          list.insertBefore(created, existing ?? null);
          existing = created;
        }
      }
      if (!existing.isEqualNode(step)) patchWorkNode(existing, step, retainedSteps);
    });
    while (list.children.length > steps.length) list.lastElementChild.remove();
  }

  // A settling turn can briefly leave the DOM while its posted answer and evidence load separately.
  // Keep per-command choices for this document, even across that gap.
  function retainWorkDisclosures(stage) {
    // Sections before a steer suffix the work id with the steering message's id.
    const disclosureKey = (work, step) => `${work.id.split(":", 1)[0]}\n${workStepIdentity(step)}`;
    let focusedKey = null;
    documentRoot.querySelectorAll("article.is-agent.is-own .discussion-work").forEach(work => {
      work.querySelectorAll("li").forEach(step => {
        const details = step.querySelector(":scope > .work-tool, :scope > .work-group-details");
        if (!details) return;
        const key = disclosureKey(work, step);
        if (details.open) openedWorkDisclosures.add(key);
        else openedWorkDisclosures.delete(key);
        if (document.activeElement === details.querySelector(":scope > summary")) focusedKey = key;
      });
    });
    let focused = null;
    stage.querySelectorAll("article.is-agent.is-own .discussion-work").forEach(work => {
      work.querySelectorAll("li").forEach(step => {
        const details = step.querySelector(":scope > .work-tool, :scope > .work-group-details");
        if (!details) return;
        const key = disclosureKey(work, step);
        details.open = openedWorkDisclosures.has(key);
        if (focusedKey === key) focused = details.querySelector(":scope > summary");
      });
    });
    return focused;
  }

  function ownRunningWork(work, root, runID) {
    const body = work?.parentElement;
    const bubble = body?.parentElement;
    const message = bubble?.parentElement;
    return work?.matches("div.discussion-work.is-running") && work.id === `work-${runID}`
      && body?.matches("div.discussion-message-body") && body.firstElementChild === work
      && bubble?.matches("div.discussion-bubble")
      && message?.matches("article.discussion-message.is-agent.is-own")
      && (message.id === "" || message.id === `message-${runID}`)
      && message.parentElement?.matches("section.discussion-transcript")
      && message.parentElement.parentElement === root;
  }

  function updateWorkClock(work, next) {
    const clock = next.querySelector(":scope > .discussion-work-summary > .discussion-work-status > time.discussion-work-clock");
    const start = clock?.getAttribute("datetime");
    if (!start || !Number.isFinite(Date.parse(start))) return;
    const toggle = work.querySelector(":scope > .discussion-work-summary > .discussion-work-status");
    if (!toggle) return;
    const existing = toggle.querySelector(":scope > time.discussion-work-clock");
    if (existing) {
      if (existing.getAttribute("datetime") !== start) existing.setAttribute("datetime", start);
    } else {
      const created = document.createElement("time");
      created.className = "discussion-work-clock";
      created.setAttribute("datetime", start);
      created.setAttribute("aria-hidden", "true");
      toggle.append(document.createTextNode(" "), created);
    }
  }

  // A structural transcript refresh keeps live evidence until the host replays its latest update.
  // A settled answer has no .is-running wrapper and follows the normal full-render path instead.
  function carryRunningWork(stage) {
    const afterSteer = work => Array.from(work.classList).find(name => name.startsWith("work-after-"));
    stage.querySelectorAll(".discussion-work.is-running[id^='work-']").forEach(work => {
      const runID = work.id.slice("work-".length);
      const previous = document.getElementById(work.id);
      if (!ownRunningWork(work, stage, runID) || !ownRunningWork(previous, documentRoot, runID)) return;
      if (afterSteer(work) !== afterSteer(previous)) return;
      const steps = pendingWorkSteps.get(previous) ?? previous.querySelector(":scope > .discussion-work-steps");
      if (steps) pendingWorkSteps.set(work, steps.cloneNode(true));
      updateWorkClock(work, previous);
      const interim = previous.nextElementSibling;
      if (interim?.matches("div.discussion-work-interim") && !work.nextElementSibling?.matches("div.discussion-work-interim")) work.after(interim.cloneNode(true));
    });
  }

  function sameNode(current, next) {
    if (current.nodeType !== next.nodeType) return false;
    return current instanceof Element ? current.outerHTML === next.outerHTML : current.nodeValue === next.nodeValue;
  }

  // The streamed answer grows at its end: the longest equal prefix of top-level nodes stays as it is, so earlier
  // blocks keep their DOM, and a selection in them survives. The block that is still growing is patched in place
  // (its text is appended to), and the rest is replaced.
  function patchInterim(preview, next) {
    const incoming = Array.from(next.childNodes);
    const current = Array.from(preview.childNodes);
    let kept = 0;
    while (kept < current.length && kept < incoming.length && sameNode(current[kept], incoming[kept])) kept++;
    if (kept < current.length && kept < incoming.length && current[kept].nodeName === incoming[kept].nodeName) {
      patchWorkNode(current[kept], incoming[kept]);
      kept++;
    }
    current.slice(kept).forEach(node => node.remove());
    incoming.slice(kept).forEach(node => preview.appendChild(node));
  }

  // Only the current own running turn can receive display-only work. Content is sanitized before
  // any nodes reach the live document; run identity and generation never become CSS selectors.
  window.peerSpecSetDiscussionWork = function (runID, markup, generationID) {
    if (typeof runID !== "string" || runID === "" || referenceText.encode(runID).length > limits.maximumIdentifierBytes
      || typeof markup !== "string" || markup.length > limits.maximumDiscussionWorkMarkupCharacters
      || typeof generationID !== "string" || generationID !== sourceGeneration) return false;
    const work = document.getElementById(`work-${runID}`);
    if (!ownRunningWork(work, documentRoot, runID)) return false;
    const stage = document.createElement("div");
    stage.innerHTML = sanitizeDocument(`\n${markup}`);
    const next = stage.firstElementChild;
    const interim = next?.nextElementSibling;
    if (!next?.matches("div.discussion-work.is-running") || next.id !== work.id
      || !(next.matches(".is-prior") || next.querySelector(":scope > .discussion-work-summary > .discussion-work-status"))
      || stage.children.length > (interim ? 2 : 1)
      || (interim && !interim.matches("div.discussion-work-interim"))) return false;
    const steps = next.querySelector(":scope > ol.discussion-work-steps");
    if (!steps || Array.from(steps.children).some(step => step.tagName !== "LI")) return false;
    const clock = next.querySelector(":scope > .discussion-work-summary > .discussion-work-status > time.discussion-work-clock");
    if (clock && !Number.isFinite(Date.parse(clock.getAttribute("datetime") ?? ""))) return false;
    // Work is display-only text, notices and command disclosures, without links, references,
    // application-owned identities or executable attributes. A file citation in a rendered thought keeps its words
    // (the settled transcript links it). Unexpected element kinds fail closed.
    steps.querySelectorAll("a").forEach(link => link.replaceWith(...link.childNodes));
    const elements = Array.from(steps.querySelectorAll("*"));
    if (elements.some(element => !workStepTags.has(element.tagName))) return false;
    elements.forEach(element => {
      for (const attribute of Array.from(element.attributes)) {
        const clockStart = attribute.name === "datetime" && element.matches("time.discussion-work-clock");
        if (attribute.name !== "class" && !clockStart) element.removeAttribute(attribute.name);
      }
    });
    pendingWorkSteps.set(work, steps);
    updateWorkClock(work, next);
    const previousInterim = work.nextElementSibling?.matches("div.discussion-work-interim") ? work.nextElementSibling : null;
    if (interim) {
      const preview = previousInterim ?? document.createElement("div");
      preview.className = "discussion-work-interim";
      if (!previousInterim) work.after(preview);
      // The streamed answer is message Markdown, sanitized above like a posted message and decorated like one.
      resolveHostReferences(interim);
      interim.querySelectorAll("a").forEach(link => {
        link.removeAttribute("target");
        link.removeAttribute("download");
        link.setAttribute("rel", "nofollow noreferrer");
      });
      highlightSwift(interim);
      installCopyControls(interim);
      patchInterim(preview, interim);
    } else previousInterim?.remove();
    applyPendingWorkSteps(work);
    updateWorkClocks(documentRoot);
    return true;
  };

  // The failed state of a turn that has not answered, of the person's own agent or of the discussion's second one
  // (`.discussion-work.is-failed` in the turn's article, which has no message id yet): "Failed" and the error as its last row, with the actions the
  // host offers as `span.discussion-work-action` marked `action-<name>`. Content carries no buttons, so the
  // renderer makes them; a click posts runFailureAction for the run the element names, and the host acts on it.
  const failureActionNames = ["retry", "newSession", "openSettings", "dismiss"];
  function ownFailedWork(message, work) {
    return work.matches("div.discussion-work.is-failed[id^='work-']")
      && message.matches("article.discussion-message:is(.is-agent.is-own, .is-second)") && message.id === ""
      && identifierPattern.test(work.id.slice("work-".length));
  }

  function installFailureActions(message, work) {
    if (!ownFailedWork(message, work)) return;
    const runID = work.id.slice("work-".length);
    work.querySelectorAll(":scope > .discussion-work-steps > li.work-failure > .discussion-work-actions > span.discussion-work-action").forEach(span => {
      const action = failureActionNames.find(name => span.classList.contains(`action-${name}`));
      if (!action) {
        span.remove();
        return;
      }
      const button = document.createElement("button");
      button.type = "button";
      button.className = "discussion-work-action";
      button.textContent = span.textContent;
      if (span.title) button.title = span.title;
      button.peerSpecRunFailure = { runID, action };
      span.replaceWith(button);
    });
  }

  documentRoot.addEventListener("click", event => {
    const button = event.target instanceof Element ? event.target.closest("button.discussion-work-action") : null;
    if (!button?.peerSpecRunFailure) return;
    event.preventDefault();
    event.stopPropagation();
    const { runID, action } = button.peerSpecRunFailure;
    window.peerSpecPostToHost("runFailureAction", { generation: sourceGeneration, runID, action });
  });

  function installWork(root) {
    root.querySelectorAll(":scope > .discussion-transcript > article.discussion-message").forEach(message => {
      const work = message.querySelector(":scope > .discussion-bubble > .discussion-message-body > .discussion-work");
      if (!work) return;
      applyPendingWorkSteps(work);
      installFailureActions(message, work);
      installLookPictures(message, work);
    });
    updateWorkClocks(root);
  }

  // A message's time in its hover row reads relative to now ("5 minutes ago"); the host gives the instant
  // (`datetime`) and the full date and time (`title`). The words are drawn when the row shows (the pointer enters the
  // message or focus moves into it), so they stay current while the transcript stays open without rendering it
  // again: today in seconds, minutes or hours, then "Yesterday" and "3 days ago", and after a week the day and
  // month, with the year when it is not this year.
  const relativeTimeFormat = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  const dayAndMonth = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" });
  const dayMonthAndYear = new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short", year: "numeric" });

  function localDay(instant) {
    const date = new Date(instant);
    return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  }

  function relativeTimeText(instant, now) {
    const minutes = Math.floor((now - instant) / 60_000);
    // Rounded: a day across a daylight saving change is 23 or 25 hours long.
    const days = Math.round((localDay(now) - localDay(instant)) / 86_400_000);
    let text;
    if (minutes < 1) text = relativeTimeFormat.format(0, "second");
    else if (minutes < 60) text = relativeTimeFormat.format(-minutes, "minute");
    else if (days === 0) text = relativeTimeFormat.format(-Math.floor(minutes / 60), "hour");
    else if (days < 7) text = relativeTimeFormat.format(-days, "day");
    else {
      const sameYear = new Date(instant).getFullYear() === new Date(now).getFullYear();
      text = (sameYear ? dayAndMonth : dayMonthAndYear).format(instant);
    }
    return text.charAt(0).toLocaleUpperCase() + text.slice(1);
  }

  const messageTimeSelector = ":scope > .discussion-message-actions > time.discussion-message-time";

  function refreshMessageTime(message) {
    const time = message.querySelector(messageTimeSelector);
    const instant = Date.parse(time?.getAttribute("datetime") ?? "");
    if (Number.isFinite(instant)) time.textContent = relativeTimeText(instant, Date.now());
  }

  // The message whose row showed last. A render words its time at once: a row under a pointer that has not moved
  // since shows before the pointer enters the new message.
  let revealedMessageID = null;

  function revealMessageTime(message) {
    if (message.parentElement?.parentElement !== documentRoot) return;
    // A running own/peer turn has no posted message identity or recorded message time yet.
    if (message.id === "") return;
    revealedMessageID = message.id;
    refreshMessageTime(message);
  }

  function refreshRevealedMessageTime(root) {
    if (revealedMessageID === null) return;
    const message = root.querySelector(`:scope > .discussion-transcript > article.discussion-message#${CSS.escape(revealedMessageID)}`);
    if (message) refreshMessageTime(message);
  }

  // Capturing: `pointerenter` does not bubble, and only a message's own enter counts, not each of its children's.
  // Resting on the time itself shows the full date and time in its place; leaving it words it relative again.
  const messageOfTime = target =>
    target.matches("time.discussion-message-time") ? target.parentElement?.parentElement : null;
  documentRoot.addEventListener("pointerenter", event => {
    if (!(event.target instanceof Element)) return;
    if (event.target.matches("article.discussion-message")) revealMessageTime(event.target);
    else if (messageOfTime(event.target) && event.target.title !== "") event.target.textContent = event.target.title;
  }, true);
  documentRoot.addEventListener("pointerleave", event => {
    if (!(event.target instanceof Element)) return;
    const message = messageOfTime(event.target);
    if (message) refreshMessageTime(message);
  }, true);
  documentRoot.addEventListener("focusin", event => {
    const message = event.target instanceof Element ? event.target.closest("article.discussion-message") : null;
    if (message) revealMessageTime(message);
  });

  // Submitted question cards and a message's "N more side chats" use native disclosures. Retain the person's open
  // ones while new messages arrive, just as work disclosures retain their state through transcript refreshes.
  const retainedDisclosure = ".discussion-question-answer[id^='question-answer-'], .discussion-side-chats-more[id^='side-chats-more-']";
  const openedDisclosures = new Set();
  documentRoot.addEventListener("toggle", event => {
    const card = event.target;
    if (!(card instanceof HTMLDetailsElement) || !card.matches(retainedDisclosure)) return;
    if (card.open) openedDisclosures.add(card.id);
    else openedDisclosures.delete(card.id);
  }, true);

  window.peerSpecRender = async function (markup, generationID, discussionMarkers, preservePosition = false, savedPosition = null) {
    stopSelectionScroll();
    const nextMarkup = String(markup);
    const nextSourceGeneration = generationID === undefined ? sourceGeneration : String(generationID);
    const retainsSelection = nextMarkup === renderedMarkup && nextSourceGeneration === sourceGeneration;
    const generation = ++renderGeneration;
    const stage = document.createElement("div");
    stage.innerHTML = sanitizeDocument(nextMarkup);
    resolveHostReferences(stage);
    const blockKeys = Array.from(stage.children, readingBlockKey);
    stage.querySelectorAll("a").forEach(function (link) {
      link.removeAttribute("target");
      link.removeAttribute("download");
      link.setAttribute("rel", "nofollow noreferrer");
    });
    highlightSwift(stage);
    const pendingViewports = [];
    // Keep the current document visible until all bounded Mermaid work finishes.
    await renderDiagramsIn(stage, generation, pendingViewports, new Set());
    if (generation !== renderGeneration) return { generation, superseded: true };
    installCopyControls(stage);
    if (!preservePosition) {
      openedDisclosures.clear();
      openedWorkDisclosures.clear();
    }
    else carryRunningWork(stage);
    stage.querySelectorAll("details.discussion-question-answer, details.discussion-side-chats-more").forEach(card => {
      card.open = openedDisclosures.has(card.id);
    });
    installWork(stage);
    const focusedCommand = preservePosition ? retainWorkDisclosures(stage) : null;
    installSuggestedReplies(stage);
    installAttachments(stage);
    installQuoteCards(stage);
    installSideChatLinks(stage);
    installForkSource(stage);
    installOptions(stage);
    refreshRevealedMessageTime(stage);
    const retainedMessageSelection = captureMessageSelection();
    const retainedView = retainsSelection ? captureReadingState() : null;
    const retainedPosition = preservePosition && renderedMarkup !== null ? captureRefreshPosition() : null;
    if (nextSourceGeneration !== sourceGeneration) {
      if (inlineSlotsGeneration !== nextSourceGeneration) {
        inlineSlotDefinitions = [];
        inlineSlotsGeneration = "";
      }
      discussionPins = [];
    }
    sourceGeneration = nextSourceGeneration;
    window.peerSpecDiagramViewports.beginGeneration(sourceGeneration);
    if (discussionMarkers !== undefined) {
      renderedDiscussionMarkers = discussionMarkers && typeof discussionMarkers === "object" && !Array.isArray(discussionMarkers)
        ? { ...discussionMarkers } : {};
    }
    renderedMarkup = nextMarkup;
    renderedSourceBlocks = Array.from(stage.children, (node, index) => ({ node, key: blockKeys[index] }));
    const content = document.createDocumentFragment();
    while (stage.firstChild) content.appendChild(stage.firstChild);
    const focusedQuestion = preservePosition
      ? document.activeElement?.closest?.("details.discussion-question-answer > summary")?.parentElement?.id
      : null;
    documentRoot.replaceChildren(content);
    restoreMessageSelection(retainedMessageSelection);
    focusedCommand?.focus({ preventScroll: true });
    if (focusedQuestion) {
      document.getElementById(focusedQuestion)?.querySelector(":scope > summary")?.focus({ preventScroll: true });
    }
    invalidateSourceElements();
    // The pointer target was an element of the replaced document; the mode itself stays.
    showPointerTarget(null);
    window.peerSpecDiagramViewports.installAll(pendingViewports, sourceGeneration).forEach((installed, index) => {
      if (!installed) {
        pendingViewports[index].container.title = "Diagram zoom is unavailable because its rendered dimensions are missing.";
      }
    });
    installDiscussionMarkers(renderedDiscussionMarkers);
    installDiscussionPins();
    const slots = synchronizeInlineSlots();
    if (retainedView) restoreReadingState(retainedView);
    else if (retainedPosition) restoreRefreshPosition(retainedPosition);
    else if (savedPosition) scrollViewportTo(savedPosition.x, savedPosition.y);
    await slots;
    if (generation !== renderGeneration) return { generation, superseded: true };
    if (retainedView && focusedDiscussionMarkerID) window.peerSpecSetFocusedDiscussion(focusedDiscussionMarkerID);
    window.peerSpecDiagramViewports.pruneDetached();
    reportReaderGeometry();
    return { generation, diagrams: documentRoot.querySelectorAll(".mermaid-diagram").length };
  };

  // Appearance and marker refreshes keep the same source; retain selection independently of replaced DOM nodes.
  function captureReadingState() {
    const selection = window.getSelection();
    const range = selection?.rangeCount === 1 ? selection.getRangeAt(0) : null;
    return {
      ...viewportOffset(),
      start: range ? sourceEndpoint(range.startContainer, range.startOffset) : null,
      end: range ? sourceEndpoint(range.endContainer, range.endOffset) : null,
      diagram: documentRoot.querySelector(".diagram-selected")?.getAttribute("data-ps-source")
    };
  }

  function restoredTextEndpoint(endpoint) {
    const span = endpoint ? sourceElementForSpan(endpoint.span) : null;
    if (!span) return null;
    const walker = document.createTreeWalker(span, NodeFilter.SHOW_TEXT);
    let remaining = endpoint.offset;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (remaining <= node.length) return { node, offset: remaining };
      remaining -= node.length;
    }
    return null;
  }

  function restoreReadingState(state) {
    const start = restoredTextEndpoint(state.start);
    const end = restoredTextEndpoint(state.end);
    if (start && end) {
      const range = document.createRange();
      range.setStart(start.node, start.offset);
      range.setEnd(end.node, end.offset);
      window.getSelection()?.removeAllRanges();
      window.getSelection()?.addRange(range);
    }
    if (state.diagram !== undefined) {
      sourceElementForSpan(Number(state.diagram))?.classList.add("diagram-selected");
    }
    scrollViewportTo(state.x, state.y);
    reportReaderGeometry();
  }

  function sendSelection(selection, geometry) {
    window.peerSpecPostToHost("sourceSelection", { generation: sourceGeneration, selection: selection || null, geometry: geometry || null });
  }

  function sendDiscussionMarker(markerID, geometry, markerIDs) {
    window.peerSpecPostToHost("discussionMarker", { generation: sourceGeneration, markerID, markerIDs, geometry: geometry || null });
  }

  function sendFocusedDiscussionPlacement(markerID, geometry) {
    const marker = focusedDiscussionMarker();
    const markerIDs = marker ? discussionMarkerGroups.get(marker) || [] : [];
    window.peerSpecPostToHost("focusedDiscussionPlacement", { generation: sourceGeneration, sequence: ++placementSequence, markerID, markerIDs, geometry: geometry || null, inlineGeometry: inlineDiscussionGeometry(markerID),
      pin: discussionTetherEnabled ? openDiscussionPinPlacement() : null });
  }

  function normalizedGeometry(rect) {
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;
    if (!Number.isFinite(viewportWidth) || !Number.isFinite(viewportHeight) || viewportWidth <= 0 || viewportHeight <= 0) return null;
    const left = Math.max(0, rect.left);
    const top = Math.max(0, rect.top);
    const right = Math.min(viewportWidth, rect.right);
    const bottom = Math.min(viewportHeight, rect.bottom);
    if (![left, top, right, bottom].every(Number.isFinite) || right <= left || bottom <= top) return null;
    return {
      x: left / viewportWidth,
      y: top / viewportHeight,
      width: (right - left) / viewportWidth,
      height: (bottom - top) / viewportHeight
    };
  }

  function normalizedInlineSlots(slots) {
    if (!Array.isArray(slots) || slots.length > maximumInlineSlots) return null;
    const identifiers = new Set();
    const result = [];
    for (let order = 0; order < slots.length; order += 1) {
      const slot = slots[order];
      if (!slot || typeof slot !== "object" || Array.isArray(slot)
        || typeof slot.id !== "string"
        || !identifierPattern.test(slot.id)
        || identifiers.has(slot.id)
        || !Number.isInteger(slot.spanIndex) || slot.spanIndex < 0 || slot.spanIndex > maximumSpanIndex
        || !Number.isFinite(slot.height) || slot.height < 0 || slot.height > maximumInlineSlotHeight) {
        return null;
      }
      const hasMarkup = Object.prototype.hasOwnProperty.call(slot, "markup");
      if (hasMarkup && (typeof slot.markup !== "string" || slot.markup.length > maximumInlineSlotMarkupCharacters)) {
        return null;
      }
      identifiers.add(slot.id);
      result.push({
        id: slot.id,
        spanIndex: slot.spanIndex,
        height: slot.height,
        markup: hasMarkup ? slot.markup : null,
        order
      });
    }
    return result;
  }

  // The first document element of each source span, outside application-owned inline slots, by span index.
  // Markers, start controls and slots look their blocks up once per block on every layout change, so a
  // document-wide query per lookup made positioning quadratic in the document's size. The index is built on
  // the first lookup after the document's content changed (`invalidateSourceElements`); an entry whose element
  // left the document or changed rebuilds it once, so a stale entry is never returned.
  const ownedInlineSlotSelector = ".peer-spec-inline-slot[data-peer-spec-inline-slot-owned=\"true\"]";
  let sourceElementIndex = null;
  // Pointer mode (below) derives its source selections and keyboard steps from the same document content, so
  // they are dropped with the index: whenever the content changes, and when the pointer mode changes.
  let pointerSelectionMemo = new WeakMap();
  let pointerKeyboardList = null;
  function invalidateSourceElements() {
    sourceElementIndex = null;
    pointerSelectionMemo = new WeakMap();
    pointerKeyboardList = null;
  }
  // After replacing a node: only a change in the shown document can stale the index. A document render changes
  // its detached stage and invalidates once the stage is shown.
  function invalidateSourceElementsUnder(node) {
    if (documentRoot.contains(node)) invalidateSourceElements();
  }
  function indexSourceElements() {
    sourceElementIndex = new Map();
    documentRoot.querySelectorAll("[data-ps-source]").forEach(candidate => {
      const key = candidate.getAttribute("data-ps-source");
      if (!sourceElementIndex.has(key) && !candidate.closest(ownedInlineSlotSelector)) {
        sourceElementIndex.set(key, candidate);
      }
    });
  }
  function sourceElementForSpan(spanIndex) {
    const key = String(spanIndex);
    if (sourceElementIndex === null) indexSourceElements();
    let element = sourceElementIndex.get(key);
    if (element && !(documentRoot.contains(element)
        && element.getAttribute("data-ps-source") === key && !element.closest(ownedInlineSlotSelector))) {
      indexSourceElements();
      element = sourceElementIndex.get(key);
    }
    return element || null;
  }

  function sourceBlockElement(source) {
    return discussionHighlightElement(source);
  }

  function removeSlotSourceMapAttributes(slot) {
    slot.removeAttribute("data-ps-source");
    slot.querySelectorAll("*").forEach(node => {
      node.removeAttribute("data-ps-source");
      node.removeAttribute("data-peer-spec-inline-slot-id");
      node.removeAttribute("data-peer-spec-inline-slot-owned");
      node.removeAttribute("data-discussion-marker-id");
      node.removeAttribute("data-peer-spec-discussion-marker-owned");
      node.classList.remove("peer-spec-inline-slot", "discussion-marker", "discussion-marker-focused", "discussion-source-focused");
    });
  }

  function inlineSlotElement(slotID) {
    return documentRoot.querySelector(`.peer-spec-inline-slot[data-peer-spec-inline-slot-owned="true"][data-peer-spec-inline-slot-id="${CSS.escape(slotID)}"]`);
  }

  async function synchronizeInlineSlots() {
    const syncGeneration = ++inlineSlotSyncGeneration;
    if (inlineSlotsGeneration !== sourceGeneration || inlineSlotDefinitions.length === 0) {
      documentRoot.querySelectorAll(".peer-spec-inline-slot[data-peer-spec-inline-slot-owned=\"true\"]").forEach(slot => slot.remove());
      renderedInlineSlotMarkup.clear();
      scheduleReaderGeometry(true);
      positionDiscussionMarkers();
      scheduleInlineSlotGeometry();
      window.peerSpecDiagramViewports.pruneDetached();
      return;
    }
    const byBlock = new Map();
    inlineSlotDefinitions.forEach(definition => {
      const source = sourceElementForSpan(definition.spanIndex);
      const block = sourceBlockElement(source);
      if (!block) return;
      const entries = byBlock.get(block) || [];
      entries.push(definition);
      byBlock.set(block, entries);
    });
    const desiredIDs = new Set(Array.from(byBlock.values()).flatMap(definitions => definitions.map(definition => definition.id)));
    documentRoot.querySelectorAll(".peer-spec-inline-slot[data-peer-spec-inline-slot-owned=\"true\"]").forEach(slot => {
      const id = slot.dataset.peerSpecInlineSlotId;
      if (id && !desiredIDs.has(id)) {
        renderedInlineSlotMarkup.delete(id);
        slot.remove();
      }
    });
    const markupRenders = [];
    byBlock.forEach((definitions, block) => {
      let previous = block;
      const isListItem = block.matches("li");
      definitions.sort((left, right) => left.order - right.order).forEach(definition => {
        let slot = inlineSlotElement(definition.id);
        const isNewSlot = !slot;
        if (!slot) slot = document.createElement("section");
        slot.className = "peer-spec-inline-slot";
        slot.dataset.peerSpecInlineSlotId = definition.id;
        slot.dataset.peerSpecInlineSlotOwned = "true";
        const kind = definition.markup === null ? "native" : "markup";
        const kindChanged = slot.dataset.peerSpecInlineSlotKind !== kind;
        slot.dataset.peerSpecInlineSlotKind = kind;
        if (definition.markup === null) {
          if (kindChanged) slot.replaceChildren();
          slot.style.height = `${definition.height}px`;
          renderedInlineSlotMarkup.delete(definition.id);
        } else {
          slot.style.removeProperty("height");
          if (isNewSlot || kindChanged || renderedInlineSlotMarkup.get(definition.id) !== definition.markup) {
            slot.innerHTML = sanitizeDocument(definition.markup);
            resolveHostReferences(slot);
            removeSlotSourceMapAttributes(slot);
            renderedInlineSlotMarkup.set(definition.id, definition.markup);
            markupRenders.push(renderDiagramsIn(slot, renderGeneration));
          }
        }
        if (previous === block && isListItem) {
          if (slot.parentElement !== block) block.appendChild(slot);
        } else if (slot.previousElementSibling !== previous) {
          previous.insertAdjacentElement("afterend", slot);
        }
        previous = slot;
      });
    });
    await Promise.all(markupRenders);
    if (syncGeneration !== inlineSlotSyncGeneration || inlineSlotsGeneration !== sourceGeneration) return;
    scheduleReaderGeometry(true);
    positionDiscussionMarkers();
    scheduleInlineSlotGeometry();
    window.peerSpecDiagramViewports.pruneDetached();
  }

  function reportInlineSlotGeometry() {
    inlineSlotAnimationFrame = null;
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;
    if (!Number.isFinite(viewportWidth) || !Number.isFinite(viewportHeight)
      || viewportWidth <= 0 || viewportHeight <= 0) return;
    const definitions = inlineSlotsGeneration === sourceGeneration ? inlineSlotDefinitions : [];
    const slots = definitions.flatMap(definition => {
      const slot = inlineSlotElement(definition.id);
      if (!slot) return [];
      const rect = slot.getBoundingClientRect();
      if (![rect.left, rect.top, rect.width, rect.height].every(Number.isFinite)) return [];
      return [{ id: definition.id, x: rect.left, y: rect.top, width: rect.width, height: rect.height }];
    });
    window.peerSpecPostToHost("inlineSlots", { generation: sourceGeneration, viewportWidth, viewportHeight, slots });
  }

  function scheduleInlineSlotGeometry() {
    if (inlineSlotAnimationFrame !== null) return;
    inlineSlotAnimationFrame = window.requestAnimationFrame(reportInlineSlotGeometry);
  }

  /// The host supplies opaque application-owned slot identities. Slot markup is display-only and deliberately
  /// cannot become a source span, discussion marker target, or native command surface.
  window.peerSpecSetInlineSlots = async function (slots, generationID) {
    if (String(generationID) !== sourceGeneration) return false;
    const definitions = normalizedInlineSlots(slots);
    if (!definitions) return false;
    // Slots change flow above the reader. Retain the same source-block anchor as a live refresh.
    const position = captureRefreshPosition();
    const generation = sourceGeneration;
    inlineSlotsGeneration = sourceGeneration;
    inlineSlotDefinitions = definitions;
    await synchronizeInlineSlots();
    if (sourceGeneration === generation && inlineSlotDefinitions === definitions) restoreRefreshPosition(position);
    return true;
  };

  function discussionCreationBlock(source) {
    if (!source || source.closest(".peer-spec-inline-slot[data-peer-spec-inline-slot-owned=\"true\"]")) return null;
    // Table cells cannot host a following flow slot safely, and list items are the useful discussion unit.
    return source.closest("table")
      || source.closest(".mermaid-diagram, .diagram-limit, .diagram-error")
      || source.closest("pre")
      || source.closest("li")
      || source.closest("p, h1, h2, h3, h4, h5, h6, blockquote")
      || source;
  }

  function discussionCreationSelectionForSources(sources) {
    const validSources = sources.filter(source => {
      const index = Number(source.getAttribute("data-ps-source"));
      return Number.isInteger(index) && index >= 0 && index <= maximumSpanIndex;
    });
    const first = validSources[0];
    const last = validSources.at(-1);
    if (!first || !last) return null;
    const startSpan = Number(first.getAttribute("data-ps-source"));
    const endSpan = Number(last.getAttribute("data-ps-source"));
    if (first.classList.contains("diagram-source")) {
      return validSources.length === 1 ? { startSpan, startOffset: 0, endSpan, endOffset: 0 } : null;
    }
    const endOffset = last.textContent.length;
    if (startSpan === endSpan && endOffset === 0) return null;
    return { startSpan, startOffset: 0, endSpan, endOffset };
  }

  // Each block's first marker in document order, in one pass over the markers.
  function discussionMarkersByBlock() {
    const markers = new Map();
    documentRoot.querySelectorAll('.discussion-marker[data-peer-spec-discussion-marker-owned="true"]').forEach(marker => {
      const block = discussionHighlightElement(discussionSourceElement(marker.dataset.discussionMarkerId));
      if (!markers.has(block)) markers.set(block, marker);
    });
    return markers;
  }

  function discussionMarkerForBlock(block) {
    return discussionMarkersByBlock().get(block) || null;
  }

  // --- Pointer mode (SPEC-015 REQ-090, DD-05) ------------------------------------------------------------------
  // The host enters the Chat (`chat`) or your agent (`own_agent`) pointer mode (peerSpecSetPointerMode) and owns that
  // choice: C, A and Escape pressed here only ask it to (pointerModeRequest). In pointer mode one box follows the target under the
  // pointer: the word under it, or, over the empty part of an element, the smallest source-mapped element; code
  // blocks and diagrams are whole objects. A click, the end of a drag or Enter posts commentTarget with the same
  // span and offset selection as any rendered selection, which the core resolves; nothing is anchored here.
  // Arrow keys move the target between elements, so the keyboard reaches every element the pointer does.
  const pointerModes = new Set(["chat", "own_agent"]);
  const pointerElementSelector = "li, p, h1, h2, h3, h4, h5, h6, td, th, blockquote, pre, .diagram-source";
  const pointerObjectSelector = "pre, .diagram-source";
  const pointerExcludedSelector = `${ownedInlineSlotSelector}, .discussion-marker, .diagram-repair-control, .copy-control, .pointer-target-box, .discussion-pin-layer, .discussion-pin-space, .discussion-chooser`;
  const wordSegmenter = new Intl.Segmenter(undefined, { granularity: "word" });
  const pointerModeKeys = new Map([["c", "chat"], ["a", "own_agent"]]);
  const pointerSteppingKeys = new Set(["Escape", "Enter", "ArrowDown", "ArrowUp"]);
  // A host that never sets a pointer mode offers none: C and A stay inert.
  let pointerModeOffered = false;
  let pointerMode = null;
  // { kind: "word" | "selection" | "element" | "diagram", element, range: Range | null }
  let pointerTarget = null;
  let pointerBox = null;
  let pointerMoveFrame = null;
  let pointerMoveEvent = null;
  // A drag that ended in a target: the click that follows it is not another target.
  let pointerDragTargeted = false;

  // Memoized per element until the content changes: the keyboard and the pointer ask about the same elements often.
  function pointerElementSelection(element) {
    if (pointerSelectionMemo.has(element)) return pointerSelectionMemo.get(element);
    const selection = computePointerElementSelection(element);
    pointerSelectionMemo.set(element, selection);
    return selection;
  }

  function computePointerElementSelection(element) {
    if (element.matches(".diagram-source")) {
      const span = Number(element.getAttribute("data-ps-source"));
      return Number.isInteger(span) && span >= 0 && span <= maximumSpanIndex
        ? { startSpan: span, startOffset: 0, endSpan: span, endOffset: 0 } : null;
    }
    const sources = element.matches("[data-ps-source]") ? [element] : [];
    element.querySelectorAll("[data-ps-source]").forEach(source => {
      if (!source.closest(`${ownedInlineSlotSelector}, .diagram-source`)) sources.push(source);
    });
    return discussionCreationSelectionForSources(sources);
  }

  function pointerRangeSelection(range) {
    const start = sourceEndpoint(range.startContainer, range.startOffset);
    const end = sourceEndpoint(range.endContainer, range.endOffset);
    return start && end ? { startSpan: start.span, startOffset: start.offset, endSpan: end.span, endOffset: end.offset } : null;
  }

  function pointerSelection(target) {
    return target.range ? pointerRangeSelection(target.range) : pointerElementSelection(target.element);
  }

  function pointerElementTarget(element) {
    if (!pointerElementSelection(element)) return null;
    return { kind: element.matches(".diagram-source") ? "diagram" : "element", element, range: null };
  }

  // The word under the point: caretRangeFromPoint answers the nearest caret even beside the end of a line, so
  // the word's own rectangles must hold the point.
  function rangeHoldsPoint(range, x, y) {
    return Array.from(range.getClientRects()).some(rect =>
      x >= rect.left - 1 && x <= rect.right + 1 && y >= rect.top - 1 && y <= rect.bottom + 1);
  }

  function pointerWordAt(x, y, element) {
    const caret = document.caretRangeFromPoint(x, y);
    const node = caret?.startContainer;
    if (!node || node.nodeType !== Node.TEXT_NODE || !element.contains(node) || !sourceEndpoint(node, 0)) return null;
    for (const segment of wordSegmenter.segment(node.data)) {
      // Segments are produced lazily: nothing after the caret's segment is computed.
      if (segment.index > caret.startOffset) break;
      const end = segment.index + segment.segment.length;
      if (!segment.isWordLike || caret.startOffset > end) continue;
      const range = document.createRange();
      range.setStart(node, segment.index);
      range.setEnd(node, end);
      if (rangeHoldsPoint(range, x, y)) return range;
    }
    return null;
  }

  function pointerTargetAt(x, y, node) {
    const element = node instanceof Element ? node : node?.parentElement;
    if (!element || !documentRoot.contains(element) || element.closest(pointerExcludedSelector)) return null;
    const object = element.closest(pointerObjectSelector);
    if (object && documentRoot.contains(object)) return pointerElementTarget(object);
    const host = element.closest(pointerElementSelector);
    if (!host || !documentRoot.contains(host)) return null;
    // Still over the word the box is on: no caret lookup or segmentation.
    if (pointerTarget?.kind === "word" && pointerTarget.element === host && rangeHoldsPoint(pointerTarget.range, x, y)) {
      return pointerTarget;
    }
    const word = pointerWordAt(x, y, host);
    if (word) return { kind: "word", element: host, range: word };
    for (let candidate = host; candidate && documentRoot.contains(candidate);
      candidate = candidate.parentElement?.closest(pointerElementSelector)) {
      const target = pointerElementTarget(candidate);
      if (target) return target;
    }
    return null;
  }

  function pointerTargetRect(target) {
    return (target.range || target.element).getBoundingClientRect();
  }

  function samePointerTarget(a, b) {
    if (a.kind !== b.kind || a.element !== b.element) return false;
    if (!a.range || !b.range) return a.range === b.range;
    return a.range.startContainer === b.range.startContainer && a.range.startOffset === b.range.startOffset
      && a.range.endContainer === b.range.endContainer && a.range.endOffset === b.range.endOffset;
  }

  function showPointerTarget(target) {
    const unchanged = target !== null && pointerTarget !== null && samePointerTarget(pointerTarget, target)
      && pointerBox?.classList.contains("pointer-target-visible");
    pointerTarget = target;
    // The box already sits on this target: no rectangle reads or style writes.
    if (unchanged) return;
    const root = document.documentElement;
    root.classList.toggle("pointer-over-text", target?.kind === "word");
    root.classList.toggle("pointer-over-object", target !== null && target.element.matches(pointerObjectSelector));
    if (!target) {
      pointerBox?.classList.remove("pointer-target-visible");
      return;
    }
    const [padX, padY] = target.kind === "word" || target.kind === "selection" ? [2, 1] : [6, 4];
    placePointerBox(pointerTargetRect(target), padX, padY,
      target.kind === "word" || target.kind === "selection" ? "text" : "element");
  }

  // Draws the pointer box around `rect` (client pixels), `padX` and `padY` outside it.
  function placePointerBox(rect, padX, padY, kind) {
    let appeared = false;
    if (!pointerBox || !documentRoot.contains(pointerBox)) {
      pointerBox = document.createElement("div");
      pointerBox.className = "pointer-target-box";
      pointerBox.setAttribute("aria-hidden", "true");
      documentRoot.appendChild(pointerBox);
      appeared = true;
    } else if (!pointerBox.classList.contains("pointer-target-visible")) {
      appeared = true;
    }
    const rootRect = documentRoot.getBoundingClientRect();
    // Client rectangles include the host's magnification (zoom on the root); the box's own pixels are scaled by it.
    const scale = documentRoot.currentCSSZoom || 1;
    pointerBox.dataset.kind = kind;
    // A box that appears starts at its target and only fades in; it glides only between targets.
    if (appeared) pointerBox.style.transition = "none";
    pointerBox.style.width = `${rect.width / scale + padX * 2}px`;
    pointerBox.style.height = `${rect.height / scale + padY * 2}px`;
    pointerBox.style.transform = `translate(${(rect.left - rootRect.left) / scale - padX}px, ${(rect.top - rootRect.top) / scale - padY}px)`;
    if (appeared) {
      pointerBox.getBoundingClientRect();
      pointerBox.style.removeProperty("transition");
    }
    pointerBox.classList.add("pointer-target-visible");
  }

  function postCommentTarget(target, mode) {
    const selection = pointerSelection(target);
    if (!selection) return false;
    window.peerSpecPostToHost("commentTarget", {
      generation: sourceGeneration, mode, kind: target.kind, selection,
      geometry: normalizedGeometry(pointerTargetRect(target)), diagramPlace: null
    });
    return true;
  }

  // Your agent mode on a rendered diagram (SPEC-034 D8): a click names the point and a drag the box it was pointed
  // at, in fractions of the diagram's drawn size at zoom 1, instead of the whole diagram. The keyboard and Chat
  // still name the whole diagram; a diagram that failed to render has no drawing and is named whole.
  const diagramPlaceDragThreshold = 4;
  // The radius of the box drawn around a point, in CSS pixels.
  const diagramPointRadius = 8;
  let diagramPlaceDrag = null;

  function diagramDrawingAt(element, x, y) {
    const container = element?.closest(".diagram-source");
    const drawing = container?.querySelector("svg");
    if (!container || !drawing || !documentRoot.contains(container)) return null;
    const rect = drawing.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0 || x < rect.left || x > rect.right || y < rect.top || y > rect.bottom) {
      return null;
    }
    return { container, drawing };
  }

  // The dragged rectangle in client pixels, kept inside the drawing.
  function diagramDragRect(drag) {
    const rect = drag.drawing.getBoundingClientRect();
    const clampX = value => Math.min(rect.right, Math.max(rect.left, value));
    const clampY = value => Math.min(rect.bottom, Math.max(rect.top, value));
    const left = clampX(Math.min(drag.startX, drag.endX));
    const top = clampY(Math.min(drag.startY, drag.endY));
    return new DOMRect(left, top, clampX(Math.max(drag.startX, drag.endX)) - left,
      clampY(Math.max(drag.startY, drag.endY)) - top);
  }

  function diagramDragMoved(drag) {
    return Math.hypot(drag.endX - drag.startX, drag.endY - drag.startY) >= diagramPlaceDragThreshold;
  }

  // The protocol's diagramPlace of a finished drag (a box) or click (a point), or null when it has no size.
  function diagramPlaceOf(drag, box) {
    const rect = drag.drawing.getBoundingClientRect();
    const view = drag.drawing.viewBox?.baseVal;
    const zoom = documentRoot.currentCSSZoom || 1;
    const diagramWidth = Math.round(view && view.width > 0 ? view.width : rect.width / zoom);
    const diagramHeight = Math.round(view && view.height > 0 ? view.height : rect.height / zoom);
    if (!(diagramWidth >= 1 && diagramHeight >= 1)) return null;
    const fraction = value => Math.min(1, Math.max(0, value));
    if (box === null) {
      return { x: fraction((drag.startX - rect.left) / rect.width), y: fraction((drag.startY - rect.top) / rect.height),
        width: null, height: null, diagramWidth, diagramHeight };
    }
    if (box.width <= 0 || box.height <= 0) return null;
    const x = fraction((box.left - rect.left) / rect.width);
    const y = fraction((box.top - rect.top) / rect.height);
    return { x, y, width: Math.min(1 - x, box.width / rect.width), height: Math.min(1 - y, box.height / rect.height),
      diagramWidth, diagramHeight };
  }

  function postDiagramPlace(drag) {
    const target = pointerElementTarget(drag.container);
    const selection = target && pointerSelection(target);
    const box = diagramDragMoved(drag) ? diagramDragRect(drag) : null;
    const place = diagramPlaceOf(drag, box);
    if (!selection || !place) return false;
    const radius = diagramPointRadius * (documentRoot.currentCSSZoom || 1);
    const rect = box ?? new DOMRect(drag.startX - radius, drag.startY - radius, radius * 2, radius * 2);
    window.peerSpecPostToHost("commentTarget", {
      generation: sourceGeneration, mode: "own_agent", kind: "diagram", selection,
      geometry: normalizedGeometry(rect), diagramPlace: place
    });
    return true;
  }

  // Capturing, so that a press on a zoomed diagram draws a box instead of panning it.
  document.addEventListener("pointerdown", event => {
    if (pointerMode !== "own_agent" || event.button !== 0) return;
    const element = event.target instanceof Element ? event.target : event.target?.parentElement;
    if (!element || element.closest(pointerExcludedSelector)) return;
    const diagram = diagramDrawingAt(element, event.clientX, event.clientY);
    if (!diagram) return;
    event.preventDefault();
    event.stopPropagation();
    diagramPlaceDrag = { pointerID: event.pointerId, ...diagram, startX: event.clientX, startY: event.clientY,
      endX: event.clientX, endY: event.clientY };
  }, true);
  document.addEventListener("pointermove", event => {
    const drag = diagramPlaceDrag;
    if (!drag || event.pointerId !== drag.pointerID) return;
    drag.endX = event.clientX;
    drag.endY = event.clientY;
    if (diagramDragMoved(drag)) {
      pointerTarget = null;
      placePointerBox(diagramDragRect(drag), 0, 0, "element");
    }
  }, true);
  document.addEventListener("pointerup", event => {
    const drag = diagramPlaceDrag;
    if (!drag || event.pointerId !== drag.pointerID) return;
    diagramPlaceDrag = null;
    event.stopPropagation();
    drag.endX = event.clientX;
    drag.endY = event.clientY;
    // The click that follows names nothing more.
    pointerDragTargeted = postDiagramPlace(drag);
    showPointerTarget(null);
  }, true);
  document.addEventListener("pointercancel", event => {
    if (diagramPlaceDrag?.pointerID !== event.pointerId) return;
    diagramPlaceDrag = null;
    showPointerTarget(null);
  }, true);

  function requestPointerMode(mode) {
    window.peerSpecPostToHost("pointerModeRequest", { generation: sourceGeneration, mode });
  }

  // The reader's text selection as a target, when it maps to source.
  function selectedTextTarget() {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount !== 1) return null;
    const range = selection.getRangeAt(0);
    if (!pointerRangeSelection(range)) return null;
    const element = range.commonAncestorContainer instanceof Element
      ? range.commonAncestorContainer : range.commonAncestorContainer.parentElement;
    const code = element?.closest("pre");
    if (code && range.toString() === code.textContent) return pointerElementTarget(code);
    return element ? { kind: "selection", element, range: range.cloneRange() } : null;
  }

  // The elements the keyboard steps through: the innermost ones (a paragraph, not the list item around it).
  // Cached until the content or the pointer mode changes.
  function pointerKeyboardElements() {
    pointerKeyboardList ??= Array.from(documentRoot.querySelectorAll(pointerElementSelector)).filter(element =>
      !element.closest(pointerExcludedSelector)
      && (element.matches(pointerObjectSelector) || element.querySelector(pointerElementSelector) === null)
      && pointerElementSelection(element) !== null);
    return pointerKeyboardList;
  }

  function revealPointerTarget(target) {
    const rect = pointerTargetRect(target);
    const top = viewportY(rect.top);
    const bottom = viewportY(rect.bottom);
    const height = viewportHeight();
    const offset = viewportOffset();
    if (top < 0) scrollViewportTo(offset.x, offset.y + top - 16);
    else if (bottom > height) scrollViewportTo(offset.x, offset.y + Math.min(top - 16, bottom - height + 16));
  }

  // The first target of the keyboard: the open discussion's element, else the first element in view.
  function initialKeyboardElement(elements) {
    const focused = focusedDiscussionMarkerID
      ? discussionHighlightElement(discussionSourceElement(focusedDiscussionMarkerID)) : null;
    const inFocused = focused ? elements.find(element => focused === element || focused.contains(element)) : undefined;
    return inFocused || elements.find(element => viewportY(element.getBoundingClientRect().bottom) > 0) || null;
  }

  function stepPointerTarget(direction) {
    const elements = pointerKeyboardElements();
    if (elements.length === 0) return;
    const current = pointerTarget
      ? elements.findIndex(element => element === pointerTarget.element || element.contains(pointerTarget.element)
        || pointerTarget.element.contains(element))
      : -1;
    const next = current === -1 ? initialKeyboardElement(elements)
      : elements[Math.max(0, Math.min(elements.length - 1, current + direction))];
    const target = next ? pointerElementTarget(next) : null;
    if (!target) return;
    showPointerTarget(target);
    revealPointerTarget(target);
  }

  document.addEventListener("pointermove", event => {
    if (pointerMode === null) return;
    pointerMoveEvent = event;
    if (pointerMoveFrame !== null) return;
    pointerMoveFrame = requestAnimationFrame(() => {
      pointerMoveFrame = null;
      const latest = pointerMoveEvent;
      // While a drag selects text the selection is the target, taken when the drag ends.
      if (pointerMode === null || !latest || latest.buttons & 1) return;
      showPointerTarget(pointerTargetAt(latest.clientX, latest.clientY, latest.target));
    });
  }, { passive: true });
  document.documentElement.addEventListener("pointerleave", () => {
    if (pointerMode !== null) showPointerTarget(null);
  });
  document.addEventListener("pointerup", event => {
    if (pointerMode === null || event.button !== 0) return;
    const element = event.target instanceof Element ? event.target : event.target?.parentElement;
    if (element?.closest(".diagram-repair-control, .copy-control")) return;
    const selected = selectedTextTarget();
    if (!selected) return;
    pointerDragTargeted = postCommentTarget(selected, pointerMode);
    if (pointerDragTargeted) window.getSelection()?.removeAllRanges();
  });
  // Capturing: in pointer mode a click chooses a target and never follows a link or selects a diagram.
  document.addEventListener("click", event => {
    if (pointerMode === null) return;
    // A press captures the pointer only once it drags (selection autoscroll), so a click names what it is on.
    const element = event.target instanceof Element ? event.target : event.target?.parentElement;
    if (!element || !documentRoot.contains(element) || element.closest(pointerExcludedSelector)) return;
    event.preventDefault();
    event.stopPropagation();
    if (pointerDragTargeted) {
      pointerDragTargeted = false;
      return;
    }
    const target = pointerTargetAt(event.clientX, event.clientY, element);
    if (target) postCommentTarget(target, pointerMode);
  }, true);
  // Capturing, so that arrow keys move the target before the host shim scrolls with them.
  document.addEventListener("keydown", event => {
    if (!pointerModeOffered || event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey
      || event.isComposing) return;
    const requested = pointerModeKeys.get(event.key.toLowerCase());
    if (!requested && !pointerSteppingKeys.has(event.key)) return;
    const element = event.target instanceof Element ? event.target : null;
    if (element?.closest("input, textarea, select, .discussion-chooser, [contenteditable]:not([contenteditable='false'])")) return;
    // A discussion transcript is not a document to comment on.
    if (documentRoot.querySelector(":scope > .discussion-transcript, :scope > .native-message-body")) return;
    if (requested && !event.shiftKey) {
      event.preventDefault();
      // With text selected the key opens the composer on the selection in that mode.
      const selected = selectedTextTarget();
      if (selected && postCommentTarget(selected, requested)) window.getSelection()?.removeAllRanges();
      else requestPointerMode(pointerMode === requested ? null : requested);
      return;
    }
    if (pointerMode === null || event.shiftKey) return;
    // Enter activates a focused pin, repair or copy button, as outside pointer mode.
    if (event.key === "Enter" && element?.closest(".discussion-pin, .diagram-repair-control, .copy-control")) return;
    if (event.key === "Escape") {
      event.preventDefault();
      requestPointerMode(null);
    } else if (event.key === "Enter") {
      if (!pointerTarget) stepPointerTarget(1);
      if (pointerTarget) {
        event.preventDefault();
        postCommentTarget(pointerTarget, pointerMode);
      }
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      stepPointerTarget(event.key === "ArrowDown" ? 1 : -1);
    }
  }, true);

  /// The host's pointer mode: `chat`, `own_agent`, or null to leave it. It outlives renders.
  window.peerSpecSetPointerMode = function (mode) {
    if (mode !== null && !pointerModes.has(mode)) return false;
    pointerModeOffered = true;
    pointerMode = mode;
    pointerDragTargeted = false;
    pointerKeyboardList = null;
    const root = document.documentElement;
    root.classList.toggle("pointer-mode", mode !== null);
    if (mode === null) delete root.dataset.pointerMode;
    else root.dataset.pointerMode = mode;
    showPointerTarget(null);
    return true;
  };

  function setDiscussionMarkerExpanded(marker, expanded) {
    const count = discussionMarkerGroups.get(marker)?.length || 1;
    const label = count > 1 ? expanded ? "Collapse discussions on this passage" : `Open ${count} discussions on this passage`
      : expanded ? "Collapse inline discussion" : "Expand inline discussion";
    marker.setAttribute("aria-label", label);
    marker.title = label;
  }

  function discussionMarkerIcon() {
    const namespace = "http://www.w3.org/2000/svg";
    const icon = document.createElementNS(namespace, "svg");
    icon.setAttribute("viewBox", "0 0 16 16");
    icon.setAttribute("aria-hidden", "true");
    icon.setAttribute("focusable", "false");
    const bubble = document.createElementNS(namespace, "path");
    bubble.setAttribute("d", "M4 2.75h8a1.75 1.75 0 0 1 1.75 1.75v5A1.75 1.75 0 0 1 12 11.25H7l-3.25 2v-2H4A1.75 1.75 0 0 1 2.25 9.5v-5A1.75 1.75 0 0 1 4 2.75z");
    icon.appendChild(bubble);
    return icon;
  }

  // Discussion metadata changes leave source nodes, selection and diagram viewports intact.
  window.peerSpecSetDiscussionMarkers = function (markers, generationID) {
    if (String(generationID) !== sourceGeneration || !markers
        || typeof markers !== "object" || Array.isArray(markers)) return false;
    renderedDiscussionMarkers = { ...markers };
    installDiscussionMarkers(renderedDiscussionMarkers);
    window.peerSpecSetFocusedDiscussion(focusedDiscussionMarkerID);
    return true;
  };

  function installDiscussionMarkers(markers) {
    if (!markers || typeof markers !== "object" || Array.isArray(markers)) return;
    documentRoot.querySelectorAll(".discussion-marker[data-peer-spec-discussion-marker-owned=\"true\"]").forEach(marker => marker.remove());
    const groups = new Map();
    Object.entries(markers).forEach(([markerID, sourceID]) => {
      if (typeof markerID !== "string" || markerID.length > limits.maximumIdentifierBytes || !Number.isInteger(sourceID) || sourceID < 0 || sourceID > maximumSpanIndex) return;
      const target = sourceElementForSpan(sourceID);
      const block = discussionHighlightElement(target);
      if (!block) return;
      if (!groups.has(block)) groups.set(block, []);
      groups.get(block).push(markerID);
    });
    groups.forEach(markerIDs => {
      const markerID = markerIDs[0];
      const marker = document.createElement("button");
      marker.type = "button";
      marker.className = "discussion-marker";
      marker.dataset.discussionMarkerId = markerID;
      marker.dataset.peerSpecDiscussionMarkerOwned = "true";
      discussionMarkerGroups.set(marker, markerIDs);
      setDiscussionMarkerExpanded(marker, false);
      marker.appendChild(discussionMarkerIcon());
      if (markerIDs.length > 1) {
        const count = document.createElement("span");
        count.className = "discussion-marker-count";
        count.setAttribute("aria-hidden", "true");
        count.textContent = String(markerIDs.length);
        marker.appendChild(count);
      }
      marker.addEventListener("click", event => {
        event.preventDefault();
        event.stopPropagation();
        sendDiscussionMarker(markerID, discussionPlacementGeometry(markerID), markerIDs);
      });
      documentRoot.appendChild(marker);
    });
    positionDiscussionMarkers();
    overviewBoundsDirty = true;
    reportScrollOverview();
  }

  // --- Discussion pins (SPEC-015 REQ-090.6) -----------------------------------------------------------------
  // A host that lists pins (peerSpecSetDiscussionPins) shows anchored discussions in the text instead of block
  // markers: each passage is tinted and underlined through CSS highlights, which never change layout. The pin
  // itself is a button in an absolutely positioned layer (in document order, for keyboard focus), drawn over an
  // empty inline space at the passage's end that reserves its room in the line, so a pin never covers text. The
  // space holds no text, so source offsets, selections and find are unchanged; it takes no pointer or selection.
  // A diagram's pin sits on its top right corner, and the pin of a passage in a code block or table that scrolls
  // sideways on that block's right edge (the space keeps its line), so scrolled text never carries a pin. The
  // layer is laid out again whenever the reader's geometry changes, at most once per animation frame; a new list
  // changes only the pins that differ. Pins are valid for the source generation they were set for; a render of a
  // new generation drops them until the host lists them again.
  const discussionPinStates = ["needsYou", "review", "draft", "open"];
  const quietAnchorHighlight = "peer-spec-discussion-anchor";
  const openAnchorHighlight = "peer-spec-discussion-anchor-open";
  const discussionPinSize = 20;
  let discussionPinsShown = false;
  let discussionPins = [];
  // Each placed pin, in document order: { key, signature, end, pins, button, target, space }, where target is a
  // DOM Range or an anchored diagram block and space the inline space at a passage's end (null for a diagram).
  let discussionPinGroups = [];
  let discussionPinLayer = null;
  let discussionPinLayoutFrame = null;
  // Whether the host draws the discussion tether (peerSpecSetDiscussionTether): focused placements then carry
  // the open pin, and every pin layout reports it again. Off, nothing is measured for it.
  let discussionTetherEnabled = false;

  function isDiscussionPin(pin) {
    if (!pin || typeof pin !== "object" || Array.isArray(pin)) return false;
    const range = pin.range;
    const span = value => Number.isInteger(value) && value >= 0 && value <= maximumSpanIndex;
    const offset = value => Number.isInteger(value) && value >= 0 && value <= limits.maximumTextOffset;
    return typeof pin.markerID === "string" && pin.markerID.length > 0
      && pin.markerID.length <= limits.maximumIdentifierBytes
      && Boolean(range) && typeof range === "object"
      && span(range.startSpan) && offset(range.startOffset) && span(range.endSpan) && offset(range.endOffset)
      && typeof pin.label === "string" && pin.label.length <= limits.maximumDiscussionTitleBytes
      && (pin.initials === null || (typeof pin.initials === "string" && pin.initials.length > 0
        && pin.initials.length <= limits.maximumIdentifierBytes))
      && (pin.color === null || (Number.isInteger(pin.color) && pin.color >= 0 && pin.color <= limits.maximumPersonColor))
      && discussionPinStates.includes(pin.state);
  }

  window.peerSpecSetDiscussionPins = function (pins, generationID) {
    if (String(generationID) !== sourceGeneration) return false;
    if (!Array.isArray(pins) || pins.length > limits.maximumDiscussionPins || !pins.every(isDiscussionPin)) {
      throw new Error("the discussion pins are not a list of valid pins");
    }
    discussionPinsShown = true;
    document.documentElement.classList.add("discussion-pins");
    discussionPins = pins.map(pin => ({ markerID: pin.markerID, range: { ...pin.range }, label: pin.label,
      initials: pin.initials, color: pin.color, state: pin.state }));
    installDiscussionPins();
    return true;
  };

  // The text position `offset` UTF-16 code units into a source span's text, as a DOM boundary.
  function discussionPinBoundary(spanIndex, offset) {
    const span = sourceElementForSpan(spanIndex);
    if (!span || span.classList.contains("diagram-source")) return null;
    const walker = document.createTreeWalker(span, NodeFilter.SHOW_TEXT);
    let remaining = offset;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (remaining <= node.length) return { node, offset: remaining };
      remaining -= node.length;
    }
    return null;
  }

  // A passage as a DOM Range, or a whole code block/diagram as its block; null when the source map does not hold it.
  function discussionPinTarget(range) {
    const start = sourceElementForSpan(range.startSpan);
    if (start?.classList.contains("diagram-source")) {
      return range.startSpan === range.endSpan ? discussionCreationBlock(start) : null;
    }
    const code = start?.closest("pre");
    if (code) {
      const whole = pointerElementSelection(code);
      if (whole && ["startSpan", "startOffset", "endSpan", "endOffset"].every(key => range[key] === whole[key])) {
        return code;
      }
    }
    const from = discussionPinBoundary(range.startSpan, range.startOffset);
    const to = discussionPinBoundary(range.endSpan, range.endOffset);
    if (!from || !to) return null;
    const passage = document.createRange();
    passage.setStart(from.node, from.offset);
    passage.setEnd(to.node, to.offset);
    return passage.collapsed ? null : passage;
  }

  // The most urgent state of a stack: needs you, then review, then a draft, then open.
  function discussionPinState(pins) {
    return discussionPinStates.find(state => pins.some(pin => pin.state === state));
  }

  function discussionPinLabel(pins) {
    const more = pins.length > 1 ? ` and ${pins.length - 1} more` : "";
    return `Discussion: ${pins[0].label}${more}`;
  }

  // Reserves the pin's room in the line at a passage's end: an empty inline element after the end boundary.
  function insertDiscussionPinSpace(range) {
    const end = discussionPinBoundary(range.endSpan, range.endOffset);
    if (!end) return null;
    const space = document.createElement("span");
    space.className = "discussion-pin-space";
    space.setAttribute("aria-hidden", "true");
    if (end.offset === end.node.length) end.node.after(space);
    else if (end.offset === 0) end.node.before(space);
    // Splitting keeps live ranges (the passages' highlights, find matches) on the same characters.
    else end.node.splitText(end.offset).before(space);
    return space;
  }

  function removeDiscussionPinGroup(group) {
    group.button.remove();
    const parent = group.space?.parentNode;
    if (!parent) return;
    group.space.remove();
    // Joins the text the space split; live ranges keep their characters.
    parent.normalize();
  }

  // A shared passage offers its named discussions before choosing one; selection sends the existing marker event.
  let discussionChooser = null;
  let discussionChooserTrigger = null;
  function closeDiscussionChooser(restoreFocus = false) {
    discussionChooser?.remove();
    discussionChooser = null;
    discussionChooserTrigger?.removeAttribute("aria-expanded");
    if (restoreFocus && discussionChooserTrigger?.isConnected) discussionChooserTrigger.focus();
    discussionChooserTrigger = null;
  }

  function chooseDiscussionPins(pins, trigger) {
    closeDiscussionChooser();
    if (pins.length === 1) {
      sendDiscussionMarker(pins[0].markerID, normalizedGeometry(trigger.getBoundingClientRect()), [pins[0].markerID]);
      return;
    }
    const menu = document.createElement("div");
    menu.className = "discussion-chooser";
    menu.setAttribute("role", "menu");
    menu.setAttribute("aria-label", "Discussions on this passage");
    const generation = sourceGeneration;
    pins.forEach((pin, index) => {
      const item = document.createElement("button");
      item.type = "button";
      item.setAttribute("role", "menuitem");
      item.tabIndex = index === 0 ? 0 : -1;
      item.textContent = pin.label;
      item.addEventListener("click", event => {
        event.stopPropagation();
        closeDiscussionChooser();
        if (generation === sourceGeneration) {
          sendDiscussionMarker(pin.markerID, normalizedGeometry(trigger.getBoundingClientRect()), [pin.markerID]);
        }
      });
      menu.appendChild(item);
    });
    menu.addEventListener("keydown", event => {
      if (event.key === "Tab") {
        closeDiscussionChooser(true);
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeDiscussionChooser(true);
        return;
      }
      if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
      event.preventDefault();
      event.stopPropagation();
      const items = Array.from(menu.children);
      const current = items.indexOf(document.activeElement);
      const next = event.key === "Home" ? 0 : event.key === "End" ? items.length - 1
        : (current + (event.key === "ArrowDown" ? 1 : items.length - 1)) % items.length;
      items.forEach((item, index) => { item.tabIndex = index === next ? 0 : -1; });
      items[next].focus();
    });
    menu.addEventListener("focusout", event => {
      if (!menu.contains(event.relatedTarget)) closeDiscussionChooser();
    });
    discussionChooser = menu;
    discussionChooserTrigger = trigger;
    trigger.setAttribute("aria-expanded", "true");
    documentRoot.appendChild(menu);
    const rootRect = documentRoot.getBoundingClientRect();
    const rect = trigger.getBoundingClientRect();
    const scale = documentRoot.currentCSSZoom || 1;
    menu.style.left = `${Math.max(0, Math.min((rect.left - rootRect.left) / scale, documentRoot.clientWidth - menu.offsetWidth))}px`;
    menu.style.maxHeight = `${Math.max(40, Math.min(240, viewportHeight() / scale - 16))}px`;
    const below = (rect.bottom - rootRect.top) / scale + 4;
    const above = (rect.top - rootRect.top) / scale - menu.offsetHeight - 4;
    menu.style.top = `${Math.max(0, viewportY(rect.bottom) + menu.offsetHeight * scale + 4 > viewportHeight() ? above : below)}px`;
    menu.firstElementChild.focus();
  }

  document.addEventListener("pointerdown", event => {
    if (discussionChooser && !discussionChooser.contains(event.target)) closeDiscussionChooser();
  });
  document.addEventListener("click", event => {
    if (pointerMode !== null || event.defaultPrevented || event.detail > 1 || !window.getSelection()?.isCollapsed) return;
    const element = event.target instanceof Element ? event.target : event.target?.parentElement;
    if (!element || element.closest("a, button, .discussion-chooser")) return;
    const groups = discussionPinGroups.filter(group => group.target instanceof Range
      ? rangeHoldsPoint(group.target, event.clientX, event.clientY) : group.target.contains(element));
    if (groups.length === 0) return;
    event.preventDefault();
    chooseDiscussionPins(groups.flatMap(group => group.pins), groups[0].button);
  });

  function createDiscussionPinGroup(key, signature, pins) {
    const target = discussionPinTarget(pins[0].range);
    if (target === null) return null;
    const button = document.createElement("button");
    button.type = "button";
    button.className = "discussion-pin";
    button.dataset.state = discussionPinState(pins);
    button.dataset.discussionMarkerId = pins[0].markerID;
    const label = discussionPinLabel(pins);
    button.setAttribute("aria-label", label);
    button.title = label;
    const initials = pins[0].initials;
    if (initials !== null && pins[0].color !== null) button.classList.add("discussion-pin-person", `person-${pins[0].color}`);
    if (initials === null) {
      button.appendChild(discussionMarkerIcon());
    } else {
      const text = document.createElement("span");
      text.setAttribute("aria-hidden", "true");
      text.textContent = initials;
      button.appendChild(text);
    }
    if (pins.length > 1) {
      button.setAttribute("aria-haspopup", "menu");
      const count = document.createElement("span");
      count.className = "discussion-pin-count";
      count.setAttribute("aria-hidden", "true");
      count.textContent = String(pins.length);
      button.appendChild(count);
    }
    // A button: Enter and Space choose it as a click does.
    button.addEventListener("click", event => {
      event.preventDefault();
      event.stopPropagation();
      chooseDiscussionPins(pins, button);
    });
    const space = target instanceof Range ? insertDiscussionPinSpace(pins[0].range) : null;
    return { key, signature, end: pins[0].range, pins, button, target, space };
  }

  // Brings the placed pins to the listed ones: a pin whose discussions did not change keeps its button (and
  // focus) and its space; the others are replaced. A render replaced the document, and with it every pin.
  function installDiscussionPins() {
    closeDiscussionChooser();
    if (!discussionPinLayer?.isConnected) {
      discussionPinGroups = [];
      discussionPinLayer = null;
    }
    const wanted = new Map();
    if (discussionPinsShown) {
      discussionPins.forEach(pin => {
        const key = `${pin.range.endSpan}:${pin.range.endOffset}`;
        if (!wanted.has(key)) wanted.set(key, []);
        wanted.get(key).push(pin);
      });
    }
    const kept = new Map();
    let spacesChanged = false;
    discussionPinGroups.forEach(group => {
      const pins = wanted.get(group.key);
      if (pins && JSON.stringify(pins) === group.signature) {
        kept.set(group.key, group);
      } else {
        spacesChanged ||= group.space !== null;
        removeDiscussionPinGroup(group);
      }
    });
    discussionPinGroups = Array.from(wanted, ([key, pins]) => {
      const group = kept.get(key);
      if (group) return group;
      const created = createDiscussionPinGroup(key, JSON.stringify(pins), pins);
      spacesChanged ||= Boolean(created?.space);
      return created;
    })
      .filter(group => group !== null)
      .sort((a, b) => a.end.endSpan - b.end.endSpan || a.end.endOffset - b.end.endOffset);
    if (!discussionPinsShown) {
      discussionPinLayer?.remove();
      discussionPinLayer = null;
    } else {
      if (discussionPinLayer === null) {
        discussionPinLayer = document.createElement("div");
        discussionPinLayer.className = "discussion-pin-layer";
        documentRoot.appendChild(discussionPinLayer);
      }
      // Document order, so keyboard focus moves through the pins as through the text; a kept pin is not moved.
      discussionPinGroups.forEach((group, index) => {
        const at = discussionPinLayer.children[index] ?? null;
        if (at !== group.button) discussionPinLayer.insertBefore(group.button, at);
      });
    }
    emphasizeOpenDiscussionPin();
    positionDiscussionPins();
    // The spaces moved text, which may move what is laid out around it without resizing the document.
    if (spacesChanged) scheduleReaderGeometry(true);
  }

  // The open thread's passage is tinted strongly and its pin ringed; every other passage quietly.
  function emphasizeOpenDiscussionPin() {
    documentRoot.querySelectorAll(".discussion-anchor-element").forEach(element => {
      element.classList.remove("discussion-anchor-element", "discussion-anchor-element-open");
    });
    const quiet = [];
    const open = [];
    discussionPinGroups.forEach(group => {
      const isOpen = group.pins.some(pin => pin.markerID === focusedDiscussionMarkerID);
      group.button.classList.toggle("discussion-pin-open", isOpen);
      if (isOpen) group.button.setAttribute("aria-current", "true");
      else group.button.removeAttribute("aria-current");
      if (group.target instanceof Range) {
        (isOpen ? open : quiet).push(group.target);
      } else {
        group.target.classList.add("discussion-anchor-element");
        group.target.classList.toggle("discussion-anchor-element-open", isOpen);
      }
    });
    if (!discussionPinsShown) return;
    // An engine without CSS highlights (an older WebKit) shows the pins without the passage tint.
    if (typeof Highlight !== "function" || !window.CSS?.highlights) return;
    window.CSS.highlights.set(quietAnchorHighlight, new Highlight(...quiet));
    window.CSS.highlights.set(openAnchorHighlight, new Highlight(...open));
  }

  function scheduleDiscussionPinLayout() {
    if (discussionPinLayoutFrame !== null || discussionPinGroups.length === 0) return;
    discussionPinLayoutFrame = window.requestAnimationFrame(() => {
      discussionPinLayoutFrame = null;
      positionDiscussionPins();
    });
  }

  // The block (a code block, a table) that scrolls sideways around `node`, or null when nothing around it does.
  // Its content moves under the block's frame, so a pin of a passage inside it is anchored to the block instead.
  function sidewaysScrollingBlock(node) {
    const block = node.parentElement?.closest("pre, table");
    if (!block || !documentRoot.contains(block)) return null;
    for (let element = node.parentElement; element; element = element.parentElement) {
      const overflowX = getComputedStyle(element).overflowX;
      if ((overflowX === "auto" || overflowX === "scroll") && element.scrollWidth > element.clientWidth) return block;
      if (element === block) break;
    }
    return null;
  }

  // Each pin is centred on the space reserved at its passage's end; a diagram's on its top right corner. A passage
  // in a block that scrolls sideways has its pin on the block's right edge, in the line of the passage, and pins
  // of one line there stand side by side, leftwards: the scrolled text never carries a pin with it.
  function positionDiscussionPins() {
    // The tether follows the open pin wherever the pins are laid out, and leaves it once it is gone.
    if (discussionTetherEnabled) scheduleFocusedDiscussionPlacement();
    if (discussionPinGroups.length === 0) return;
    const rootRect = documentRoot.getBoundingClientRect();
    // Client rectangles are magnified (peerSpecSetMagnification); the pins' offsets are CSS pixels of the root.
    const scale = documentRoot.currentCSSZoom || 1;
    const size = discussionPinSize * scale;
    // Pins already standing on a block's edge, by block and line.
    const edgePins = new Map();
    // Reads before writes: one layout for every pin.
    const places = discussionPinGroups.map(group => {
      if (!(group.target instanceof Range)) {
        if (!group.target.isConnected) return null;
        const rect = group.target.getBoundingClientRect();
        return { left: rect.right - size / 2, top: rect.top - size / 2 };
      }
      if (!group.space?.isConnected) return null;
      const rect = group.space.getBoundingClientRect();
      const top = rect.top + (rect.height - size) / 2;
      const block = sidewaysScrollingBlock(group.space);
      if (!block) return { left: rect.left + (rect.width - size) / 2, top };
      const line = `${Math.round(top)}`;
      const lines = edgePins.get(block) ?? new Map();
      edgePins.set(block, lines);
      const beside = lines.get(line) ?? 0;
      lines.set(line, beside + 1);
      return { left: block.getBoundingClientRect().right - size / 2 - beside * (size + 4 * scale), top };
    });
    discussionPinGroups.forEach((group, index) => {
      const place = places[index];
      const valid = place !== null && [place.left, place.top, rootRect.left, rootRect.top].every(Number.isFinite);
      group.button.hidden = !valid;
      if (!valid) return;
      group.button.style.left = `${(place.left - rootRect.left) / scale}px`;
      group.button.style.top = `${(place.top - rootRect.top) / scale}px`;
    });
  }

  // The pin that holds the open discussion, for the host's tether: its square in client coordinates (a hovered
  // pin's scale left out) and the right edge of the reading column. Null when no drawn pin holds it, or when
  // it lies beyond what a report may carry.
  function openDiscussionPinPlacement() {
    const group = discussionPinGroups.find(group => group.pins.some(pin => pin.markerID === focusedDiscussionMarkerID));
    if (!group || group.button.hidden || !group.button.isConnected) return null;
    const rect = group.button.getBoundingClientRect();
    const rootRect = documentRoot.getBoundingClientRect();
    const scale = documentRoot.currentCSSZoom || 1;
    const size = discussionPinSize * scale;
    const padding = Number.parseFloat(getComputedStyle(documentRoot).paddingRight);
    const placement = {
      x: rect.left + (rect.width - size) / 2,
      y: rect.top + (rect.height - size) / 2,
      width: size,
      height: size,
      columnRight: rootRect.right - (Number.isFinite(padding) ? padding * scale : 0)
    };
    const fits = Object.entries(placement).every(([key, value]) => {
      const limit = key === "y" ? limits.maximumDocumentHeight : limits.maximumGeometryMagnitude;
      return Number.isFinite(value) && Math.abs(value) <= limit;
    });
    return fits ? placement : null;
  }

  window.peerSpecSetDiscussionTether = function (enabled) {
    if (typeof enabled !== "boolean") throw new Error("the discussion tether is neither on nor off");
    discussionTetherEnabled = enabled;
    if (enabled) scheduleFocusedDiscussionPlacement();
    return true;
  };

  function discussionSourceElement(markerID) {
    const sourceID = renderedDiscussionMarkers[markerID];
    if (!Number.isInteger(sourceID)) return null;
    return sourceElementForSpan(sourceID);
  }

  function discussionHighlightElement(source) {
    return discussionCreationBlock(source);
  }

  function positionDiscussionMarkers() {
    const rootRect = documentRoot.getBoundingClientRect();
    const documentPadding = Number.parseFloat(getComputedStyle(documentRoot).paddingLeft);
    const baseGutter = Number.isFinite(documentPadding) ? Math.max(0, documentPadding - 32) : 0;
    // Reads before writes: one layout for every marker.
    const markers = Array.from(documentRoot.querySelectorAll(".discussion-marker[data-peer-spec-discussion-marker-owned=\"true\"]"));
    const rects = markers.map(marker => {
      const block = discussionHighlightElement(discussionSourceElement(marker.dataset.discussionMarkerId));
      const rect = block?.getBoundingClientRect();
      return rect && [rect.left, rect.top, rootRect.left, rootRect.top].every(Number.isFinite) ? rect : null;
    });
    markers.forEach((marker, index) => {
      const rect = rects[index];
      marker.hidden = rect === null;
      if (rect === null) return;
      marker.style.left = `${baseGutter}px`;
      marker.style.top = `${Math.max(0, rect.top - rootRect.top)}px`;
    });
  }

  // A narrow top-edge strip identifies the source block without making a full-width
  // rectangle choose a distant popover edge. Geometry is visual only; native code
  // still verifies the marker identity and current attachment before opening it.
  // Full source bounds keep the native card below its block even during partially offscreen scrolling.
  function inlineDiscussionGeometry(markerID) {
    const block = discussionHighlightElement(discussionSourceElement(markerID));
    if (!block || window.innerWidth <= 0 || window.innerHeight <= 0) return null;
    const rect = block.getBoundingClientRect();
    return { x: rect.left / window.innerWidth, y: rect.top / window.innerHeight,
      width: rect.width / window.innerWidth, height: rect.height / window.innerHeight,
      documentX: rect.left + window.scrollX, documentY: rect.top + window.scrollY,
      documentWidth: rect.width, documentHeight: rect.height,
      scrollX: window.scrollX, scrollY: window.scrollY,
      viewportWidth: window.innerWidth, viewportHeight: window.innerHeight };
  }

  function discussionPlacementGeometry(markerID) {
    const highlight = discussionHighlightElement(discussionSourceElement(markerID));
    if (!highlight) return null;
    const rect = highlight.getBoundingClientRect();
    const left = Math.max(0, rect.left);
    const top = Math.max(0, rect.top);
    const right = Math.min(window.innerWidth, rect.right);
    const bottom = Math.min(window.innerHeight, rect.bottom);
    if (![left, top, right, bottom].every(Number.isFinite) || right <= left || bottom <= top) return null;
    return normalizedGeometry({
      left: Math.max(left, right - Math.min(12, right - left)),
      top,
      right,
      bottom: Math.min(bottom, top + Math.min(28, bottom - top))
    });
  }

  function clearFocusedDiscussion() {
    documentRoot.querySelectorAll(".discussion-source-focused").forEach(node => {
      node.classList.remove("discussion-source-focused");
    });
    documentRoot.querySelectorAll(".discussion-marker[data-peer-spec-discussion-marker-owned=\"true\"]").forEach(marker => {
      marker.classList.remove("discussion-marker-focused");
      marker.removeAttribute("aria-current");
      setDiscussionMarkerExpanded(marker, false);
    });
  }

  function focusedDiscussionMarker() {
    if (!focusedDiscussionMarkerID) return null;
    return discussionMarkerForBlock(discussionHighlightElement(discussionSourceElement(focusedDiscussionMarkerID)));
  }

  function reportFocusedDiscussionPlacement() {
    placementAnimationFrame = null;
    if (!focusedDiscussionMarkerID) return;
    const marker = focusedDiscussionMarker();
    sendFocusedDiscussionPlacement(
      focusedDiscussionMarkerID,
      marker ? discussionPlacementGeometry(focusedDiscussionMarkerID) : null
    );
  }

  function scheduleFocusedDiscussionPlacement() {
    if (!focusedDiscussionMarkerID || placementAnimationFrame !== null) return;
    placementAnimationFrame = window.requestAnimationFrame(reportFocusedDiscussionPlacement);
  }

  window.peerSpecSetFocusedDiscussion = function (markerID) {
    clearFocusedDiscussion();
    focusedDiscussionMarkerID = typeof markerID === "string" && Object.prototype.hasOwnProperty.call(renderedDiscussionMarkers, markerID)
      ? markerID
      : null;
    // Extra scroll extent after the document lets even its last block keep a card below it.
    // Existing blocks keep their positions: no discussion content is inserted into document flow.
    updateDiscussionScrollSpace();
    emphasizeOpenDiscussionPin();
    if (!focusedDiscussionMarkerID) return false;
    const source = discussionSourceElement(focusedDiscussionMarkerID);
    const highlight = discussionHighlightElement(source);
    if (highlight) highlight.classList.add("discussion-source-focused");
    const marker = focusedDiscussionMarker();
    if (marker) {
      marker.classList.add("discussion-marker-focused");
      marker.setAttribute("aria-current", "true");
      setDiscussionMarkerExpanded(marker, true);
    }
    scheduleFocusedDiscussionPlacement();
    return Boolean(marker);
  };

  // Explicit inbox/browser navigation may reveal the same thread repeatedly without refocusing the composer.
  window.peerSpecFocusDiscussion = function (markerID, generationID, reveal, reserveScrollSpace = true) {
    if (String(generationID) !== sourceGeneration) return false;
    reservesDiscussionScrollSpace = reserveScrollSpace === true;
    const focused = window.peerSpecSetFocusedDiscussion(markerID);
    if (!reveal) return true;
    if (!focused) return false;
    const source = discussionSourceElement(markerID);
    if (!source) return false;
    revealAtTop(source);
    scheduleFocusedDiscussionPlacement();
    return true;
  };

  function clearDiagramSelection() {
    documentRoot.querySelectorAll(".diagram-selected").forEach(node => node.classList.remove("diagram-selected"));
  }

  function selectDiagram(container, sourceID) {
    clearDiagramSelection();
    container.classList.add("diagram-selected");
    container.focus();
    sendSelection(
      { startSpan: Number(sourceID), startOffset: 0, endSpan: Number(sourceID), endOffset: 0 },
      normalizedGeometry(container.getBoundingClientRect())
    );
  }

  function bindDiagramSelection(container, sourceID) {
    if (sourceID === null || !/^[0-9]{1,5}$/.test(sourceID)) return;
    container.setAttribute("data-ps-source", sourceID);
    container.classList.add("diagram-source");
    container.tabIndex = 0;
    container.addEventListener("click", event => {
      // A drag or double-click selects visible text, independently of discussion anchoring.
      if (event.defaultPrevented || event.detail > 1 || !window.getSelection()?.isCollapsed) return;
      selectDiagram(container, sourceID);
    });
    container.addEventListener("keydown", event => {
      if (event.target === container && (event.key === "Enter" || event.key === " ")) {
        event.preventDefault();
        selectDiagram(container, sourceID);
      }
    });
  }

  function sourceEndpoint(node, offset) {
    const element = node.nodeType === Node.ELEMENT_NODE ? node : node.parentElement;
    const span = element?.closest("[data-ps-source]");
    if (!span || !documentRoot.contains(span) || span.classList.contains("diagram-source")
      || span.closest(".peer-spec-inline-slot[data-peer-spec-inline-slot-owned=\"true\"]")) return null;
    const range = document.createRange();
    range.selectNodeContents(span);
    range.setEnd(node, offset);
    return { span: Number(span.getAttribute("data-ps-source")), offset: range.toString().length };
  }

  // Keep drag selection moving at viewport edges. No animation frame runs outside an active edge drag.
  // The pointer's y is kept in reader-viewport coordinates, so it stays at the edge while the content moves.
  let selectionDrag = null;
  let selectionScrollFrame = null;
  // How far a press moves, in CSS pixels, before it is a drag.
  const selectionDragThreshold = 4;
  function stopSelectionScroll() {
    if (selectionScrollFrame !== null) cancelAnimationFrame(selectionScrollFrame);
    selectionScrollFrame = null;
    selectionDrag = null;
  }
  function selectionScrollDirection(y) {
    const height = viewportHeight();
    const edge = Math.min(48, height / 4);
    if (y < edge) return -Math.min(1, (edge - y) / edge);
    if (y > height - edge) return Math.min(1, (y - height + edge) / edge);
    return 0;
  }
  function scrollSelection(now) {
    selectionScrollFrame = null;
    const drag = selectionDrag;
    const selection = window.getSelection();
    if (!drag || drag.generation !== sourceGeneration || !selection?.anchorNode
      || !documentRoot.contains(selection.anchorNode)) { stopSelectionScroll(); return; }
    const direction = selectionScrollDirection(drag.y);
    if (!direction) { drag.started = now; drag.previous = now; return; }
    const elapsed = Math.min(32, Math.max(1, now - drag.previous));
    drag.previous = now;
    const speed = 240 + 720 * direction * direction;
    const acceleration = Math.min(1.8, 1 + (now - drag.started) / 1500);
    const old = viewportOffset();
    scrollViewportTo(old.x, old.y + Math.sign(direction) * speed * acceleration * elapsed / 1000);
    if (viewportOffset().y === old.y) return;
    const visibleY = Math.max(1, Math.min(viewportHeight() - 2, drag.y));
    const caret = document.caretRangeFromPoint(
      Math.max(1, Math.min(window.innerWidth - 1, drag.x)),
      visibleY - viewportY(0));
    if (caret && sourceEndpoint(caret.startContainer, caret.startOffset)) {
      selection.setBaseAndExtent(selection.anchorNode, selection.anchorOffset, caret.startContainer, caret.startOffset);
    }
    selectionScrollFrame = requestAnimationFrame(scrollSelection);
  }
  documentRoot.addEventListener("pointerdown", event => {
    stopSelectionScroll();
    const target = event.target instanceof Element ? event.target : event.target.parentElement;
    if (event.button !== 0 || documentRoot.querySelector(":scope > .discussion-transcript")
      || !target?.closest("[data-ps-source]")
      || target.closest("button, a, .mermaid-container, .peer-spec-inline-slot")) return;
    selectionDrag = { pointerID: event.pointerId, x: event.clientX, y: viewportY(event.clientY),
      pressX: event.clientX, pressY: event.clientY, captured: false,
      started: performance.now(), previous: performance.now(), generation: sourceGeneration };
  });
  document.addEventListener("pointermove", event => {
    if (!selectionDrag || event.pointerId !== selectionDrag.pointerID) return;
    if (!(event.buttons & 1)) { stopSelectionScroll(); return; }
    // The document captures the pointer once the press becomes a drag, so the selection keeps scrolling when the
    // pointer leaves the frame; a press that does not move keeps its click on its own target. Only an actual
    // pressed pointer is captured: synthetic fixtures have no active capture target.
    if (!selectionDrag.captured && event.isTrusted
        && Math.hypot(event.clientX - selectionDrag.pressX, event.clientY - selectionDrag.pressY) >= selectionDragThreshold) {
      documentRoot.setPointerCapture(event.pointerId);
      selectionDrag.captured = true;
    }
    const oldDirection = Math.sign(selectionScrollDirection(selectionDrag.y));
    selectionDrag.x = event.clientX;
    selectionDrag.y = viewportY(event.clientY);
    const direction = Math.sign(selectionScrollDirection(selectionDrag.y));
    if (oldDirection !== direction) selectionDrag.started = performance.now();
    if (direction && selectionScrollFrame === null) {
      selectionDrag.previous = performance.now();
      selectionScrollFrame = requestAnimationFrame(scrollSelection);
    }
  });
  document.addEventListener("pointerup", stopSelectionScroll);
  document.addEventListener("pointercancel", stopSelectionScroll);
  documentRoot.addEventListener("lostpointercapture", stopSelectionScroll);
  window.addEventListener("blur", stopSelectionScroll);

  document.addEventListener("selectionchange", () => {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed || selection.rangeCount !== 1) {
      if (!documentRoot.querySelector(".diagram-selected")) sendSelection(null);
      return;
    }
    clearDiagramSelection();
    const range = selection.getRangeAt(0);
    const start = sourceEndpoint(range.startContainer, range.startOffset);
    const end = sourceEndpoint(range.endContainer, range.endOffset);
    if (!start || !end) { sendSelection(null); return; }
    sendSelection(
      { startSpan: start.span, startOffset: start.offset, endSpan: end.span, endOffset: end.offset },
      normalizedGeometry(range.getBoundingClientRect())
    );
  });

  // Shrink trailing space only as the reader scrolls out of it, so dismiss/delete never clamps scrollY.
  // A host that owns scrolling reserves this space after the frame itself: padding measured in the frame's
  // own viewport units would grow a frame that is sized to its document.
  function updateDiscussionScrollSpace() {
    if (hostViewport) return;
    if (focusedDiscussionMarkerID && reservesDiscussionScrollSpace) {
      if (!documentRoot.style.paddingBottom) {
        restingDiscussionPadding = parseFloat(getComputedStyle(documentRoot).paddingBottom);
      }
      documentRoot.style.paddingBottom = "100vh";
      return;
    }
    if (!documentRoot.style.paddingBottom) return;
    const padding = parseFloat(getComputedStyle(documentRoot).paddingBottom);
    const unpaddedHeight = document.scrollingElement.scrollHeight - padding;
    const required = Math.ceil(Math.max(0, window.scrollY + window.innerHeight - unpaddedHeight));
    documentRoot.style.paddingBottom = required > restingDiscussionPadding ? required + "px" : "";
  }

  let overviewScrollingEnabled = false;
  let overviewEndSpans = {};
  let overviewBoundsDirty = true;
  let overviewBounds = {};
  let overviewMarkers = {};
  let overviewHeight = 0;
  let lastOverviewReport = null;
  let overviewScrollRequestID = null;
  let readerGeometryFrame = null;
  let readerLayoutChanged = false;
  let readerViewportWidth = null;
  let resizeBlocks = [];
  let resizePosition = null;
  let resizePositionSettle = null;
  // How long scrolling rests before the resize position is measured precisely.
  const resizePositionSettleMilliseconds = 120;

  // Cache block bounds only after layout. Ordinary scrolling finds its visible block without
  // remeasuring source nodes; a text range keeps the same line visible when width changes. Only a
  // `precise` capture measures that range; otherwise the block's cached bounds place it.
  function captureResizePosition(precise) {
    if (!overviewScrollingEnabled || !resizeBlocks.length) return null;
    const position = { generation: sourceGeneration, x: window.scrollX, y: window.scrollY };
    if (window.scrollY <= 1) return { ...position, edge: "top" };
    if (document.scrollingElement.scrollHeight - window.innerHeight - window.scrollY <= 1) {
      return { ...position, edge: "bottom" };
    }
    let first = 0;
    let last = resizeBlocks.length;
    while (first < last) {
      const middle = (first + last) >>> 1;
      if (resizeBlocks[middle].bottom <= window.scrollY) first = middle + 1;
      else last = middle;
    }
    const block = resizeBlocks[first];
    if (!block) return position;
    const top = block.top - window.scrollY;
    const range = precise ? document.caretRangeFromPoint(block.left + 2, Math.max(1, top + 2)) : null;
    if (range && block.node.contains(range.startContainer)
        && range.startContainer.nodeType === Node.TEXT_NODE && range.startContainer.length > 0) {
      const offset = Math.min(range.startOffset, range.startContainer.length - 1);
      range.setStart(range.startContainer, offset);
      range.setEnd(range.startContainer, offset + 1);
      const rect = range.getBoundingClientRect();
      if (rect.height > 0) return { ...position, range, top: rect.top };
    }
    // Diagrams, code and gaps retain their relative visible point within the same mounted block.
    return { ...position, node: block.node, top: Math.max(0, top),
      fraction: Math.max(0, -top) / Math.max(1, block.bottom - block.top) };
  }

  function restoreResizePosition() {
    const position = resizePosition;
    if (!position || position.generation !== sourceGeneration) return;
    let y = position.y;
    if (position.edge === "top") y = 0;
    else if (position.edge === "bottom") y = document.scrollingElement.scrollHeight - window.innerHeight;
    else if (position.range?.startContainer.isConnected) {
      y = window.scrollY + position.range.getBoundingClientRect().top - position.top;
    } else if (position.node?.isConnected) {
      const rect = position.node.getBoundingClientRect();
      y = window.scrollY + rect.top + position.fraction * rect.height - position.top;
    }
    window.scrollTo({ left: position.x, top: y, behavior: "instant" });
  }
  window.peerSpecSetOverviewScrolling = function (enabled, endSpans) {
    overviewEndSpans = endSpans || {};
    overviewBoundsDirty = true;
    overviewScrollingEnabled = enabled === true;
    document.documentElement.classList.toggle("reader-overview-scrolling", overviewScrollingEnabled);
    // New marker extents are reported at once: a host that scrolls the frame itself (hosts/tauri.js) sends no
    // scroll that would report them.
    if (overviewScrollingEnabled) scheduleReaderGeometry(true);
  };
  window.peerSpecScrollOverview = function (value, generationID, requestID = null) {
    if (!overviewScrollingEnabled || String(generationID) !== sourceGeneration
      || !Number.isFinite(value) || value < 0 || value > 1
      || (requestID !== null && (typeof requestID !== "string"
        || !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(requestID)))) return false;
    window.scrollTo({ top: value * Math.max(0, document.scrollingElement.scrollHeight - window.innerHeight),
      left: window.scrollX, behavior: "instant" });
    overviewScrollRequestID = requestID;
    scheduleReaderGeometry(false);
    return true;
  };
  function reportScrollOverview() {
    if (!overviewScrollingEnabled) return;
    const height = document.scrollingElement.scrollHeight;
    if (height <= 0 || window.innerHeight <= 0) return;
    if (overviewBoundsDirty) {
      overviewBounds = {};
      Object.keys(renderedDiscussionMarkers).forEach(id => {
        const element = discussionHighlightElement(discussionSourceElement(id));
        const endElement = discussionHighlightElement(sourceElementForSpan(overviewEndSpans[id]));
        if (!element || !endElement) return;
        const rect = element.getBoundingClientRect();
        const endRect = endElement.getBoundingClientRect();
        overviewBounds[id] = { start: rect.top + window.scrollY,
          end: Math.max(rect.bottom, endRect.bottom) + window.scrollY };
      });
    }
    if (overviewBoundsDirty || overviewHeight !== height) {
      overviewMarkers = {};
      Object.entries(overviewBounds).forEach(([id, bounds]) => {
        const start = Math.max(0, Math.min(1, bounds.start / height));
        overviewMarkers[id] = { start, end: Math.max(start, Math.min(1, bounds.end / height)) };
      });
      overviewHeight = height;
      overviewBoundsDirty = false;
    }
    const offset = Math.max(0, window.scrollY);
    if (lastOverviewReport?.generation === sourceGeneration && lastOverviewReport.offset === offset
        && lastOverviewReport.viewport === window.innerHeight && lastOverviewReport.height === height
        && lastOverviewReport.requestID === overviewScrollRequestID
        && lastOverviewReport.markers === overviewMarkers) return;
    lastOverviewReport = { generation: sourceGeneration, offset,
      viewport: window.innerHeight, height, markers: overviewMarkers, requestID: overviewScrollRequestID };
    window.peerSpecPostToHost("scrollOverview", lastOverviewReport);
  }

  // Source-relative gutter positions and passage extents do not change when only the viewport scrolls.
  // Scroll/visual-viewport bursts share one animation frame; layout changes invalidate their cache.
  function scheduleReaderGeometry(layoutChanged) {
    readerLayoutChanged ||= layoutChanged;
    if (readerGeometryFrame !== null) return;
    readerGeometryFrame = window.requestAnimationFrame(() => {
      readerGeometryFrame = null;
      const changed = readerLayoutChanged;
      readerLayoutChanged = false;
      reportReaderGeometry(changed);
    });
  }

  function reportReaderGeometry(layoutChanged = true) {
    if (readerViewportWidth !== null && readerViewportWidth !== window.innerWidth) {
      restoreResizePosition();
      layoutChanged = true;
    }
    readerViewportWidth = window.innerWidth;
    if (layoutChanged) overviewBoundsDirty = true;
    updateDiscussionScrollSpace();
    reportScrollOverview();
    window.peerSpecDiagramViewports.geometryChanged();
    if (layoutChanged) {
      positionDiscussionMarkers();
      scheduleDiscussionPinLayout();
    }
    // A scroll reports the placement itself (`scrolled`), in the frame that scrolled, not one later.
    if (layoutChanged) scheduleFocusedDiscussionPlacement();
    scheduleInlineSlotGeometry();
    if (layoutChanged && overviewScrollingEnabled) {
      resizeBlocks = renderedSourceBlocks.map(({ node }) => {
        const rect = node.getBoundingClientRect();
        return { node, left: rect.left, top: rect.top + window.scrollY, bottom: rect.bottom + window.scrollY };
      });
    }
    // A scroll frame keeps a cheap position from the cached blocks and measures the line once scrolling rests,
    // so that a later resize keeps that line; a layout change measures it at once.
    if (resizePositionSettle !== null) window.clearTimeout(resizePositionSettle);
    resizePositionSettle = null;
    resizePosition = captureResizePosition(layoutChanged);
    if (!layoutChanged && resizePosition !== null) {
      const width = window.innerWidth;
      resizePositionSettle = window.setTimeout(() => {
        resizePositionSettle = null;
        // A resize since then is restored from the position taken before it.
        if (width === window.innerWidth) resizePosition = captureResizePosition(true);
      }, resizePositionSettleMilliseconds);
    }
  }

  new ResizeObserver(() => {
    scheduleReaderGeometry(true);
    scheduleMessageSelection();
    const transcript = documentRoot.querySelector(":scope > .discussion-transcript");
    if (!transcript) return;
    window.peerSpecPostToHost("contentHeight", {
      generation: sourceGeneration, height: Math.ceil(documentRoot.getBoundingClientRect().height)
    });
  }).observe(documentRoot);

  function scrolled() {
    scheduleReaderGeometry(false);
    scheduleMessageSelection();
    scheduleFocusedDiscussionPlacement();
  }

  window.addEventListener("scroll", scrolled, { passive: true });
  window.addEventListener("resize", () => {
    scheduleReaderGeometry(true);
    scheduleMessageSelection();
  });
  window.addEventListener("peer-spec-diagram-resize", () => scheduleReaderGeometry(true));
  window.visualViewport?.addEventListener("scroll", scrolled, { passive: true });
  window.visualViewport?.addEventListener("resize", () => scheduleReaderGeometry(true));

  window.peerSpecRevealAnchor = function (anchor) {
    if (!anchorPattern.test(anchor)) {
      return false;
    }
    const target = document.getElementById(anchor);
    if (!target) {
      return false;
    }
    revealAtTop(target);
    return true;
  };

  // The passage a citation last revealed, marked until its highlight has faded.
  let citedPassage = null;
  let citedPassageTimer = null;

  /// Shows the passage of a source span, for a link or citation that names a line: its block (the
  /// paragraph, list item, heading, table row or code block) a third of the way down the reader, so
  /// the text before it gives context, briefly highlighted. A block taller than the space below that
  /// point is placed by the span itself, so the cited line stays in view.
  window.peerSpecRevealSpan = function (spanIndex, generationID) {
    if (!Number.isInteger(spanIndex) || spanIndex < 0 || String(generationID) !== sourceGeneration) return false;
    const target = sourceElementForSpan(spanIndex);
    if (!target) return false;
    const block = target.closest("tr") || discussionCreationBlock(target) || target;
    const lead = viewportHeight() / 3;
    const placed = block.getBoundingClientRect().height <= viewportHeight() - lead ? block : target;
    revealAtTop(placed, lead);
    showCitedPassage(placed);
    return true;
  };

  // Marks `placed` (an element, or null when only a text range is marked) and `excerptRange` until the highlight has
  // faded; a passage revealed meanwhile replaces it.
  function showCitedPassage(placed, excerptRange = null) {
    clearCitedPassage();
    citedPassage = placed;
    citedPassage?.classList.add("cited-passage");
    if (excerptRange !== null) {
      CSS.highlights.set(revealedExcerptHighlight, new Highlight(excerptRange));
      excerptHighlighted = true;
    }
    citedPassageTimer = window.setTimeout(clearCitedPassage, 2400);
  }

  function clearCitedPassage() {
    window.clearTimeout(citedPassageTimer);
    citedPassage?.classList.remove("cited-passage");
    citedPassage = null;
    if (excerptHighlighted) {
      CSS.highlights.delete(revealedExcerptHighlight);
      excerptHighlighted = false;
    }
  }

  // The text node and offset of the characters of `body`, read as a transcript message's text (its text nodes in
  // order outside the reported activity, quote cards and side-chat links) with every run of white space as one space.
  // The excerpt of a reply is such text, so its first match in a message is the passage it was taken from.
  function findExcerpt(body, excerpt) {
    const walker = document.createTreeWalker(body, NodeFilter.SHOW_TEXT, {
      acceptNode: node => node.parentElement.closest(unquotableInMessage) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT
    });
    let text = "";
    const origins = [];
    let spaced = false;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      for (let offset = 0; offset < node.length; offset += 1) {
        const space = /\s/.test(node.data[offset]);
        if (space && spaced) continue;
        spaced = space;
        text += space ? " " : node.data[offset];
        origins.push({ node, offset });
      }
    }
    const wanted = excerpt.replace(/\s+/g, " ").trim();
    const index = wanted === "" ? -1 : text.indexOf(wanted);
    if (index < 0) return null;
    const first = origins[index];
    const last = origins[index + wanted.length - 1];
    const range = document.createRange();
    range.setStart(first.node, first.offset);
    range.setEnd(last.node, last.offset + 1);
    return range;
  }

  // The excerpt itself is marked with a custom highlight (`::highlight(revealed-excerpt)` in reader.css), which takes a
  // fill but no box or animation, in the accent of the cited-passage tint. It is steady until it goes, which is also
  // how Reduce Motion shows a revealed passage.
  const revealedExcerptHighlight = "revealed-excerpt";
  let excerptHighlighted = false;

  /// Shows a posted message of the transcript a third of the way down the view, with the first match of `excerpt` in its
  /// body, or the whole message when there is none, briefly highlighted like a revealed span. A message taller than the
  /// space below that point is placed by the excerpt's block instead, so the excerpt stays in view. Returns false when
  /// the transcript has no such message.
  window.peerSpecRevealMessage = function (messageID, excerpt) {
    if (typeof messageID !== "string" || !identifierPattern.test(messageID) || (excerpt !== null && typeof excerpt !== "string")) return false;
    const article = messageArticle(messageID);
    const bubble = article?.querySelector(":scope > .discussion-bubble");
    if (!bubble) return false;
    const range = excerpt === null ? null : findExcerpt(messageBodyOf(article), excerpt);
    const lead = viewportHeight() / 3;
    const fits = article.getBoundingClientRect().height <= viewportHeight() - lead;
    const block = range?.startContainer.parentElement.closest("p, li, pre, blockquote, td, th, h1, h2, h3, h4, h5, h6");
    revealAtTop(fits || !block ? article : block, lead);
    if (range === null) showCitedPassage(bubble);
    else showCitedPassage(null, range);
    return true;
  };

  // Themed diagrams follow the effective appearance: the system's, or the host's explicit
  // `data-appearance` on the root element, so a host only sets the attribute.
  function refreshAppearance() {
    const current = isDarkAppearance();
    if (displayedAppearance === current) return;
    displayedAppearance = current;
    if (renderedMarkup !== null) {
      void refreshDiagramAppearance();
    }
    // An option preview states its colour scheme; a frame whose scheme differs from this document's is painted
    // opaque, so each preview is written again in the new one.
    documentRoot.querySelectorAll("iframe.peer-option-preview").forEach(frame => {
      // A design preview takes light or dark from the design's own styles.
      if (typeof frame.peerSpecPreviewHtml === "string" && !frame.peerSpecPreviewContext) {
        frame.srcdoc = optionPreviewDocument(frame.peerSpecPreviewHtml, null);
      }
    });
  }
  appearance.addEventListener("change", refreshAppearance);
  new MutationObserver(refreshAppearance).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-appearance"]
  });
}());
