// Serves the renderer as the Tauri app does (tauri.html in a sandboxed frame) beside a harness page that plays
// the content surface (desktop/src/features/reader/ContentSurface.tsx): it sizes the frame to documentHeight,
// owns scrolling, and times host calls. Environment: MARKS=1 adds stage timing marks to peerSpecRender (read
// back as marksOpen and marksRerender); CV=1 adds the rejected `content-visibility: auto` experiment.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { generate } from "./generate.mjs";

export function start(rendererRoot, vendorRoot, port) {
  const renderer = rendererRoot;
  const vendor = vendorRoot;
  const protocol = fs.readFileSync(path.join(renderer, "protocol.json"), "utf8");
  const documents = {
    large: generate({ sections: 400, diagrams: 50 }),
    medium: generate({ sections: 100, diagrams: 12 }),
  };
  const harness = fs.readFileSync(new URL("./harness.html", import.meta.url), "utf8");
  const types = { ".js": "text/javascript", ".css": "text/css", ".html": "text/html", ".json": "application/json" };
  const server = http.createServer((request, response) => {
    const url = new URL(request.url, "http://127.0.0.1");
    let body = null;
    let file = null;
    if (url.pathname === "/harness.html") body = harness;
    else if (url.pathname === "/r/probe.js") body = fs.readFileSync(new URL("./probe.js", import.meta.url));
    else if (url.pathname === "/r/tauri.html") {
      body = fs.readFileSync(path.join(renderer, "hosts", "tauri.html"), "utf8")
        .replace('<script src="host-definitions.js">', '<script src="probe.js"></script>\n  <script src="host-definitions.js">')
        .replace("</style>", process.env.CV ? "#document > * { content-visibility: auto; contain-intrinsic-size: auto 120px; }\n</style>" : "</style>");
    }
    else if (url.pathname.startsWith("/markup/")) body = JSON.stringify(documents[url.pathname.slice(8)]);
    else if (url.pathname === "/r/host-definitions.js") {
      body = `window.peerSpecProtocol = ${protocol};\nwindow.peerSpecTauriOrigins = { asset: "http://127.0.0.1:${port}/asset" };`;
    } else if (url.pathname === "/r/renderer.js" && process.env.MARKS) {
      // Harness-only timing marks after stages of peerSpecRender (probe.js defines __t).
      let source = fs.readFileSync(path.join(renderer, "renderer.js"), "utf8");
      // Each mark goes after the statement that starts with its anchor text.
      const mark = (text, label) => {
        const at = source.indexOf(text);
        if (at < 0) throw new Error("mark anchor missing: " + text);
        const end = source.indexOf(";", at) + 1;
        source = source.slice(0, end) + ` window.__t && __t(${JSON.stringify(label)});` + source.slice(end);
      };
      mark("    stopSelectionScroll();\n", "start");
      mark("stage.innerHTML = sanitizeDocument(nextMarkup);", "sanitize");
      mark("const blockKeys = Array.from(stage.children, readingBlockKey);", "keys");
      mark("highlightSwift(stage);", "links+highlight");
      mark("await renderDiagramsIn(stage", "diagrams");
      mark("documentRoot.replaceChildren(content);", "swap");
      mark("    installDiscussionMarkers(renderedDiscussionMarkers);\n", "viewports+markers");
      mark("    installDiscussionCreationControls();\n    if (retainedView)", "controls");
      mark("await slots;", "restore+slots");
      mark("    reportReaderGeometry();\n    return { generation, diagrams", "geometry");
      body = source;
    } else if (url.pathname.startsWith("/r/vendor/")) file = path.join(vendor, url.pathname.slice(10));
    else if (url.pathname.startsWith("/r/")) file = path.join(renderer, url.pathname.slice(3));
    if (file !== null) {
      if (!fs.existsSync(file)) { response.writeHead(404); response.end(); return; }
      body = fs.readFileSync(file);
    }
    if (body === null) { response.writeHead(404); response.end(); return; }
    response.writeHead(200, { "content-type": types[path.extname(url.pathname)] || "application/json", "cache-control": "no-store" });
    response.end(body);
  });
  return new Promise(resolve => server.listen(port, "127.0.0.1", () => resolve(server)));
}
