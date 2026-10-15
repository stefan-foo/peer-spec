import AppKit
import WebKit

/// Runs the packaged renderer and verifies diagram zoom state including interrupted pointer drags.
@main
@MainActor
struct DiagramZoomDriver {
    static func main() {
        guard let renderer = rendererDirectory(arguments: CommandLine.arguments) else {
            fatalError("pass --renderer-directory with the packaged Renderer directory")
        }
        let probe = DiagramZoomProbe(rendererURL: renderer.appendingPathComponent("index.html"))
        probe.start()
        let deadline = Date().addingTimeInterval(10)
        while !probe.finished && probe.failure == nil && Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        guard probe.finished, probe.failure == nil else {
            fatalError(probe.failure ?? "diagram zoom driver timed out at \(probe.stage)")
        }
        print("DIAGRAM_ZOOM_WEBKIT=PASS")
    }

    private static func rendererDirectory(arguments: [String]) -> URL? {
        guard let index = arguments.firstIndex(of: "--renderer-directory"), arguments.indices.contains(index + 1) else { return nil }
        let directory = URL(fileURLWithPath: arguments[index + 1], isDirectory: true)
        return FileManager.default.fileExists(atPath: directory.appendingPathComponent("index.html").path) ? directory : nil
    }
}

@MainActor
private final class DiagramZoomProbe: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    private let rendererURL: URL
    private var webView: WKWebView?
    private var window: NSWindow?
    var failure: String?
    var finished = false
    private(set) var stage = "renderer navigation"

    init(rendererURL: URL) { self.rendererURL = rendererURL }

    func start() {
        _ = NSApplication.shared
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        installRendererHost(on: configuration, rendererURL: rendererURL)
        configuration.userContentController.add(self, name: "diagramProbeStage")
        let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 900, height: 700), configuration: configuration)
        view.navigationDelegate = self
        let window = NSWindow(contentRect: view.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.contentView = view
        window.orderFrontRegardless()
        webView = view
        self.window = window
        view.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        if let stage = message.body as? String { self.stage = stage }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { @MainActor [weak self, weak webView] in
            guard let self, let webView else { return }
            do {
                let result = try await webView.callAsyncJavaScript(
                    """
                    const reportStage = stage => window.webkit.messageHandlers.diagramProbeStage.postMessage(stage);
                    reportStage("diagram rendering");
                    const markup = `<p data-ps-source="0">Before diagram</p><pre><code class="language-mermaid">flowchart TD\nA--&gt;B</code></pre><p data-ps-source="1">Between diagrams</p><pre><code class="language-mermaid">flowchart LR\nC--&gt;D</code></pre><p data-ps-source="2">After diagram</p>`;
                    await window.peerSpecRender(markup, "diagram-generation-1", {});
                    reportStage("viewport discovery");
                    const waitForDiagrams = async () => {
                      for (let i = 0; i < 100; i += 1) {
                        if (document.querySelectorAll('.diagram-viewport').length >= 2) return true;
                        await new Promise(resolve => setTimeout(resolve, 10));
                      }
                      return false;
                    };
                    if (!await waitForDiagrams()) return { ok: false, error: "two diagram viewports were not rendered" };
                    const viewports = Array.from(document.querySelectorAll('.diagram-viewport'));
                    reportStage("first animation frame");
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const idOf = viewport => viewport.dataset.peerSpecDiagramId || viewport.id || viewport.closest('.mermaid-diagram')?.dataset.peerSpecDiagramId;
                    const first = viewports[0], second = viewports[1];
                    const firstID = idOf(first), secondID = idOf(second);
                    if (!firstID || !secondID) return { ok: false, error: "diagram viewport IDs are missing" };
                    const canvas = first.querySelector('.diagram-canvas'), otherCanvas = second.querySelector('.diagram-canvas');
                    const svg = first.querySelector('svg'), otherSVG = second.querySelector('svg');
                    if (!canvas || !otherCanvas || !svg || !otherSVG) return { ok: false, error: "diagram canvas or SVG is missing" };
                    const outerRect = first.getBoundingClientRect();
                    const paragraph = document.querySelector('[data-ps-source="1"]');
                    const initialCanvasRect = canvas.getBoundingClientRect();
                    const initial = { transform: canvas.style.transform, other: otherCanvas.style.transform, width: outerRect.width, height: outerRect.height, canvasWidth: initialCanvasRect.width, canvasHeight: initialCanvasRect.height, canvasLeft: initialCanvasRect.left, canvasTop: initialCanvasRect.top, paragraph: paragraph?.getBoundingClientRect().toJSON() };
                    // Zoom lays the canvas out at its zoomed size; its scale is its width against the fitted width.
                    const scaleOf = element => element.getBoundingClientRect().width / initial.canvasWidth;
                    const invalid = [
                      window.peerSpecZoomDiagram("missing", 2, 0.5, 0.5, "diagram-generation-1") === false,
                      window.peerSpecZoomDiagram(firstID, NaN, 0.5, 0.5, "diagram-generation-1") === false,
                      window.peerSpecZoomDiagram(firstID, 2, -0.1, 0.5, "diagram-generation-1") === false,
                      window.peerSpecZoomDiagram(firstID, 2, 0.5, 0.5, "stale") === false
                    ].every(Boolean);
                    const center = { x: outerRect.left + outerRect.width / 2, y: outerRect.top + outerRect.height / 2 };
                    reportStage("center zoom");
                    const centerZoomAccepted = window.peerSpecZoomDiagram(firstID, 2, 0.5, 0.5, "diagram-generation-1") === true;
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const centerRect = first.getBoundingClientRect(), zoomedCanvas = canvas.getBoundingClientRect();
                    const centerU = (center.x - initial.canvasLeft) / initial.canvasWidth;
                    const centerV = (center.y - initial.canvasTop) / initial.canvasHeight;
                    const centerFocal = { x: zoomedCanvas.left + zoomedCanvas.width * centerU, y: zoomedCanvas.top + zoomedCanvas.height * centerV };
                    const centerStable = Math.abs(centerFocal.x - center.x) < 2 && Math.abs(centerFocal.y - center.y) < 2;
                    const onlyChosenChanged = canvas.style.transform !== initial.transform && otherCanvas.style.transform === initial.other
                      && first.querySelector('svg') === svg && second.querySelector('svg') === otherSVG;
                    const dimensionsStable = Math.abs(first.getBoundingClientRect().width - initial.width) < 0.5 && Math.abs(first.getBoundingClientRect().height - initial.height) < 0.5;
                    const offCenterAccepted = window.peerSpecZoomDiagram(firstID, 2, 0.25, 0.75, "diagram-generation-1") === true;
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const offRect = first.getBoundingClientRect();
                    const offCanvas = canvas.getBoundingClientRect();
                    const offPoint = { x: offRect.left + offRect.width * 0.25, y: offRect.top + offRect.height * 0.75 };
                    const expectedOrigin = (point, previousOrigin, start, length, content) => content <= length
                      ? start + (length - content) / 2 : Math.min(start, Math.max(start + length - content, point - (point - previousOrigin) * 2));
                    const offCenterStable = Math.abs(offRect.width - initial.width) < 0.5 && Math.abs(offRect.height - initial.height) < 0.5
                      && Math.abs(offCanvas.left - expectedOrigin(offPoint.x, zoomedCanvas.left, offRect.left, offRect.width, offCanvas.width)) < 2
                      && Math.abs(offCanvas.top - expectedOrigin(offPoint.y, zoomedCanvas.top, offRect.top, offRect.height, offCanvas.height)) < 2;
                    first.dispatchEvent(new WheelEvent('wheel', { deltaY: 20, bubbles: true, cancelable: true }));
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const panned = canvas.getBoundingClientRect();
                    const panStable = Math.abs(panned.top - Math.max(offRect.bottom - offCanvas.height, offCanvas.top - 20)) < 2
                      && first.querySelector('svg') === svg && otherCanvas.style.transform === initial.other;
                    // Synthetic pointers cannot acquire WebKit capture; emulate only that API,
                    // while exercising the real DOM listeners and rendered transforms.
                    let captured = false;
                    first.setPointerCapture = () => { captured = true; };
                    first.hasPointerCapture = () => captured;
                    first.releasePointerCapture = () => { captured = false; };
                    const pointer = (target, type, buttons, y) => target.dispatchEvent(new PointerEvent(type,
                      { pointerId: 7, button: 0, buttons, clientX: center.x, clientY: y, bubbles: true, cancelable: true }));
                    const nextFrame = () => new Promise(resolve => requestAnimationFrame(resolve));
                    let dragLifecycle = true;
                    const endings = [
                      () => pointer(window, 'pointerup', 0, center.y + 12),
                      () => pointer(first, 'pointermove', 0, center.y + 24),
                      () => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })),
                      () => window.dispatchEvent(new Event('blur')),
                      () => pointer(window, 'pointercancel', 0, center.y + 12),
                      () => pointer(first, 'lostpointercapture', 0, center.y + 12),
                      () => pointer(document.body, 'pointerdown', 1, center.y),
                      () => window.peerSpecResetDiagram(firstID, "diagram-generation-1")
                    ];
                    for (const end of endings) {
                      window.peerSpecResetDiagram(firstID, "diagram-generation-1");
                      window.peerSpecZoomDiagram(firstID, 4, 0.5, 0.5, "diagram-generation-1");
                      await nextFrame();
                      const before = canvas.style.transform;
                      pointer(first, 'pointerdown', 1, center.y);
                      pointer(first, 'pointermove', 1, center.y + 12);
                      await nextFrame();
                      dragLifecycle &&= canvas.style.transform !== before && captured;
                      end();
                      await nextFrame();
                      const stopped = canvas.style.transform;
                      pointer(first, 'pointermove', 1, center.y + 40);
                      await nextFrame();
                      dragLifecycle &&= !captured && !first.classList.contains('diagram-panning')
                        && canvas.style.transform === stopped;
                    }
                    window.peerSpecZoomDiagram(firstID, 4, 0.5, 0.5, "diagram-generation-1");
                    const sameGenerationRender = await window.peerSpecRender(markup, "diagram-generation-1", {});
                    await waitForDiagrams();
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const retainedCanvas = document.querySelector('.diagram-viewport .diagram-canvas');
                    const retainedScale = retainedCanvas ? scaleOf(retainedCanvas) : 0;
                    const appearancePreserved = Math.abs(retainedScale - 4) < 0.01 && Boolean(sameGenerationRender?.generation);
                    const fitAccepted = typeof window.peerSpecResetDiagram === 'function' && window.peerSpecResetDiagram(firstID, "diagram-generation-1") === true;
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const fitRestored = retainedCanvas ? Math.abs(scaleOf(retainedCanvas) - 1) < 0.01 : false;
                    await window.peerSpecRender(markup, "diagram-generation-2", {});
                    await waitForDiagrams();
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const resetCanvas = document.querySelector('.diagram-viewport .diagram-canvas');
                    const resetScale = resetCanvas ? scaleOf(resetCanvas) : 0;
                    const resetOnGeneration = Math.abs(resetScale - 1) < 0.01;
                    window.peerSpecZoomDiagram(firstID, 64, 0.5, 0.5, "diagram-generation-2");
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const upperBound = Math.abs(scaleOf(resetCanvas) - 8) < 0.01;
                    window.peerSpecZoomDiagram(firstID, 1 / 64, 0.5, 0.5, "diagram-generation-2");
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const boundsRespected = upperBound && Math.abs(scaleOf(resetCanvas) - 1) < 0.01;
                    const currentParagraph = document.querySelector('[data-ps-source="1"]');
                    const paragraphStable = currentParagraph && initial.paragraph && Math.abs(currentParagraph.getBoundingClientRect().top - initial.paragraph.top) < 0.5 && Math.abs(currentParagraph.getBoundingClientRect().width - initial.paragraph.width) < 0.5;
                    return { ok: dragLifecycle && invalid && centerZoomAccepted && onlyChosenChanged && centerStable && dimensionsStable && offCenterAccepted && offCenterStable && panStable && fitAccepted && fitRestored && appearancePreserved && resetOnGeneration && boundsRespected && paragraphStable, error: JSON.stringify({ dragLifecycle, invalid, centerZoomAccepted, onlyChosenChanged, centerStable, dimensionsStable, offCenterAccepted, offCenterStable, panStable, fitAccepted, fitRestored, appearancePreserved, resetOnGeneration, boundsRespected, paragraphStable, zoomedWidth: zoomedCanvas.width }) };
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                ) as? [String: Any]
                guard result?["ok"] as? Bool == true else {
                    failure = result?["error"] as? String ?? "diagram zoom assertions failed"
                    return
                }
                finished = true
            } catch {
                failure = "JavaScript driver error: \(String(reflecting: error))"
            }
        }
    }
}

/// Injects the packaged renderer protocol (`protocol.json`) and WebKit host shim (`hosts/webkit.js`) exactly
/// as the app does, so the renderer's `window.peerSpecHost.post` reaches the handlers a probe registers.
@MainActor
private func installRendererHost(on configuration: WKWebViewConfiguration, rendererURL: URL) {
    let directory = rendererURL.deletingLastPathComponent()
    let shim = directory
        .appendingPathComponent("hosts", isDirectory: true)
        .appendingPathComponent("webkit.js", isDirectory: false)
    let protocolFile = directory.appendingPathComponent("protocol.json", isDirectory: false)
    do {
        let protocolJSON = try String(contentsOf: protocolFile, encoding: .utf8)
        let definition = "Object.defineProperty(window, \"peerSpecProtocol\", { value: Object.freeze(\(protocolJSON)) });"
        let source = try String(contentsOf: shim, encoding: .utf8)
        for script in [definition, source] {
            configuration.userContentController.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true)
            )
        }
    } catch {
        fatalError("renderer protocol or host shim is unavailable in \(directory.path): \(error.localizedDescription)")
    }
}
