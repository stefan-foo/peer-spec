(function () {
  "use strict";

  const documentRoot = document.getElementById("document");
  const assetPattern = /^peerspec-asset:\/\/[a-f0-9]{64}-image-(?:png|jpeg|gif|webp)\/?$/;
  const documentPattern = /^peerspec-document:\/\/\/[A-Za-z0-9._~%/-]+(?:#[A-Za-z0-9._~%/-]*)?$/;
  const mermaidConfiguration = /^\s*%%\s*\{\s*(?:init|config)\s*:/im;
  const maximumDiagrams = 20;
  const maximumDiagramCharacters = 100000;
  const appearance = window.matchMedia("(prefers-color-scheme: dark)");
  let renderGeneration = 0;
  let renderedMarkup = null;

  if (!documentRoot || typeof DOMPurify === "undefined" || typeof mermaid === "undefined") {
    throw new Error("Packaged renderer dependencies are unavailable.");
  }

  DOMPurify.addHook("uponSanitizeAttribute", function (node, data) {
    const tag = node.nodeName.toLowerCase();
    const attribute = data.attrName.toLowerCase();
    if (attribute === "src") {
      data.keepAttr = tag === "img" && assetPattern.test(data.attrValue);
      return;
    }
    if (attribute === "href") {
      data.keepAttr = tag === "a"
        && (data.attrValue.startsWith("#") || documentPattern.test(data.attrValue));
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
      theme: appearance.matches ? "dark" : "base"
    };
    if (!appearance.matches) {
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
    mermaid.initialize(configuration);
  }

  configureMermaid();

  function sanitizeDocument(markup) {
    return DOMPurify.sanitize(markup, {
      USE_PROFILES: { html: true },
      FORBID_TAGS: ["script", "style", "iframe", "object", "embed", "form", "input", "button", "textarea", "select", "svg", "math", "audio", "video"],
      FORBID_ATTR: ["style", "srcset", "formaction", "download", "target"],
      ALLOW_DATA_ATTR: false,
      SANITIZE_DOM: true,
      ALLOWED_URI_REGEXP: /^(?:#|peerspec-(?:asset|document):)/i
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
    const explanation = document.createElement("p");
    explanation.textContent = message;
    const source = document.createElement("pre");
    const sourceCode = document.createElement("code");
    sourceCode.textContent = code.textContent;
    source.appendChild(sourceCode);
    container.append(explanation, source);
    code.parentElement.replaceWith(container);
  }

  async function renderDiagram(code, index, generation) {
    const definition = code.textContent;
    if (definition.length > maximumDiagramCharacters) {
      replaceWithLimitation(code, "This Mermaid diagram exceeds the 100,000 character renderer limit.", "diagram-limit");
      return;
    }
    if (mermaidConfiguration.test(definition)) {
      replaceWithLimitation(code, "Mermaid configuration directives are not supported. The source remains visible below.", "diagram-error");
      return;
    }
    const container = document.createElement("div");
    container.className = "mermaid-diagram";
    container.setAttribute("role", "img");
    container.setAttribute("aria-label", "Mermaid diagram");
    try {
      const result = await mermaid.render("peer-spec-diagram-" + generation + "-" + index, definition);
      if (generation !== renderGeneration) {
        return;
      }
      const cleanSVG = sanitizeSVG(result.svg);
      if (!cleanSVG || !/<svg(?:\s|>)/i.test(cleanSVG)) {
        throw new Error("The generated diagram did not contain a safe SVG.");
      }
      container.innerHTML = cleanSVG;
      code.parentElement.replaceWith(container);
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

  async function renderDiagrams(generation) {
    const diagrams = Array.from(documentRoot.querySelectorAll("pre > code.language-mermaid"));
    for (let index = 0; index < diagrams.length; index += 1) {
      if (generation !== renderGeneration) {
        return;
      }
      if (index >= maximumDiagrams) {
        replaceWithLimitation(
          diagrams[index],
          "Only the first 20 Mermaid diagrams are rendered. This source remains available.",
          "diagram-limit"
        );
        continue;
      }
      await renderDiagram(diagrams[index], index, generation);
    }
  }

  function highlightSwift() {
    if (typeof hljs === "undefined") {
      return;
    }
    documentRoot.querySelectorAll("pre > code.language-swift").forEach(function (code) {
      hljs.highlightElement(code);
    });
  }

  window.peerSpecRender = async function (markup) {
    renderedMarkup = String(markup);
    renderGeneration += 1;
    const generation = renderGeneration;
    configureMermaid();
    const cleanMarkup = sanitizeDocument(renderedMarkup);
    documentRoot.innerHTML = cleanMarkup;
    documentRoot.querySelectorAll("a").forEach(function (link) {
      link.removeAttribute("target");
      link.removeAttribute("download");
      link.setAttribute("rel", "nofollow noreferrer");
    });
    highlightSwift();
    await renderDiagrams(generation);
    return { generation: generation, diagrams: documentRoot.querySelectorAll(".mermaid-diagram").length };
  };

  window.peerSpecRevealAnchor = function (anchor) {
    if (!/^(?:h-[0-9]+|md-[\p{L}\p{N}_-]{1,4096})$/u.test(anchor)) {
      return false;
    }
    const target = document.getElementById(anchor);
    if (!target) {
      return false;
    }
    target.scrollIntoView({ block: "start", inline: "nearest" });
    return true;
  };

  appearance.addEventListener("change", function () {
    if (renderedMarkup !== null) {
      void window.peerSpecRender(renderedMarkup);
    }
  });
}());
