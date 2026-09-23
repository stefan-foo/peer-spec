import AppKit
import WebKit

/// Loads the packaged renderer in isolated WebKit and checks source selection, marker placement, and inline flow slots.
@main
@MainActor
struct RendererCallbackDriver {
    static func main() {
        guard let rendererDirectory = rendererDirectory(arguments: CommandLine.arguments) else {
            fatalError("pass --renderer-directory with the packaged Renderer directory")
        }
        if CommandLine.arguments.contains("--messages-only") {
            checkMessages(rendererDirectory: rendererDirectory)
            return
        }
        let probe = RendererCallbackProbe(rendererURL: rendererDirectory.appendingPathComponent("index.html"))
        probe.start()

        let deadline = Date().addingTimeInterval(8)
        while (!probe.finished || probe.receivedSelection?.generation != "42" || probe.receivedPlacement?.generation != "42" || probe.receivedInlineSlots == nil || !probe.sawNegativeInlineSlot
            || probe.placementCount < 2 || probe.startDiscussions.count < 5 || probe.groupedMarkerIDs == nil || (probe.receivedInlineSlots?.slots.first?.y ?? 0) >= 0), probe.failure == nil, Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        guard let selection = probe.receivedSelection else {
            fatalError(probe.failure ?? "renderer selection did not reach the native bridge")
        }
        guard selection.generation == "42", selection.startSpan == 0, selection.endSpan == 0,
              selection.startOffset == 0, selection.endOffset == 7,
              probe.sawSelectionGeometry else {
            fatalError("renderer selection payload was not current source-map evidence: \(selection)")
        }
        guard let placement = probe.receivedPlacement,
              placement.generation == "42", placement.markerID == "fixture-marker",
              probe.sawPlacementGeometry, probe.sawFullBlockPlacement, probe.sawOffscreenBlockPlacement,
              probe.sawStableDocumentPlacement, probe.focusHighlightIsPresent, probe.placementCount >= 2 else {
            fatalError("renderer focused-marker placement failed: placement=\(String(describing: probe.receivedPlacement)), geometry=\(probe.sawPlacementGeometry), full=\(probe.sawFullBlockPlacement), offscreen=\(probe.sawOffscreenBlockPlacement), stable=\(probe.sawStableDocumentPlacement), documentY=\(probe.documentPlacementSamples), highlight=\(probe.focusHighlightIsPresent), count=\(probe.placementCount)")
        }
        guard probe.slotGenerationRefused, probe.slotFlowReserved, probe.slotCollapsedFlow,
              probe.slotOrderingPreserved, probe.slotSourceMapsExcluded, probe.slotMarkupRetained, probe.listSlotRetainedInListItem,
              let inlineSlots = probe.receivedInlineSlots,
              inlineSlots.generation == "42", inlineSlots.viewportWidth > 0, inlineSlots.viewportHeight > 0,
              inlineSlots.slots.count == 1, inlineSlots.slots[0].id == "negative-slot",
              inlineSlots.slots[0].y < 0, inlineSlots.slots[0].width > 0, inlineSlots.slots[0].height >= 700 else {
            fatalError(probe.failure ?? "renderer inline slots failed: generation=\(probe.slotGenerationRefused) reserved=\(probe.slotFlowReserved) collapsed=\(probe.slotCollapsedFlow) ordered=\(probe.slotOrderingPreserved) excluded=\(probe.slotSourceMapsExcluded) markup=\(probe.slotMarkupRetained) list=\(probe.listSlotRetainedInListItem) geometry=\(String(describing: probe.receivedInlineSlots))")
        }
        guard probe.creationDefaultDisabled, probe.creationGenerationRefused, probe.creationControlsSeparated,
              probe.creationControlsAligned, probe.discussionMarkersAligned,
              probe.creationSlotsExcluded, probe.creationControlsDescribed, probe.revealGenerationRefused, probe.revealUnknownIDRefused,
              probe.revealOwnedSlotAccepted, probe.startDiscussions.contains(where: {
                  $0.generation == "42" && $0.startSpan == 2 && $0.startOffset == 0 && $0.endSpan == 3 && $0.endOffset == 4 && $0.geometryIsPresent
              }), probe.startDiscussions.contains(where: {
                  $0.generation == "42" && $0.startSpan == 4 && $0.startOffset == 0 && $0.endSpan == 5 && $0.endOffset == 4 && $0.geometryIsPresent
              }), probe.startDiscussions.contains(where: {
                  $0.generation == "42" && $0.startSpan == 6 && $0.startOffset == 0 && $0.endSpan == 6 && $0.endOffset == 9 && $0.geometryIsPresent
              }), probe.startDiscussions.contains(where: {
                  $0.generation == "42" && $0.startSpan == 7 && $0.startOffset == 0 && $0.endSpan == 8 && $0.endOffset == 5 && $0.geometryIsPresent
              }), probe.startDiscussions.contains(where: {
                  $0.generation == "42" && $0.startSpan == 9 && $0.startOffset == 0 && $0.endSpan == 9 && $0.endOffset == 0 && $0.geometryIsPresent
              }) else {
            fatalError(probe.failure ?? "renderer discussion-start controls failed: disabled=\(probe.creationDefaultDisabled), generation=\(probe.creationGenerationRefused), separated=\(probe.creationControlsSeparated), aligned=\(probe.creationControlsAligned)/\(probe.discussionMarkersAligned), excluded=\(probe.creationSlotsExcluded), described=\(probe.creationControlsDescribed), reveal=\(probe.revealGenerationRefused)/\(probe.revealUnknownIDRefused)/\(probe.revealOwnedSlotAccepted), callbacks=\(probe.startDiscussions)")
        }
        guard probe.groupedMarkerIDs == ["fixture-marker", "second", "third"] else {
            fatalError("grouped marker did not identify every discussion for the native card")
        }
        guard probe.sawGroupedFocusedPlacement else {
            fatalError("focused placement did not identify the other discussions on its block")
        }
        print("RENDERER_GROUPED_DISCUSSIONS=PASS")
        print("RENDERER_SELECTION_CALLBACK=PASS")
        print("RENDERER_FOCUSED_PLACEMENT_CALLBACK=PASS")
        print("RENDERER_INLINE_SLOT_FLOW=PASS")
        print("RENDERER_DISCUSSION_START_CALLBACK=PASS")
        guard probe.appearancePreservedSelection else { fatalError("appearance changed source selection or scroll position") }
        print("RENDERER_APPEARANCE_SELECTION=PASS")
        print("RENDERER_APPEARANCE_DOM_VIEWPORT=PASS")
        print("RENDERER_DISCUSSION_CLOSE_SCROLL=PASS")
        checkSelectionScrolling(rendererDirectory: rendererDirectory)
        checkMessages(rendererDirectory: rendererDirectory)
    }

    private static func checkSelectionScrolling(rendererDirectory: URL) {
        let probe = SelectionScrollingProbe(rendererURL: rendererDirectory.appendingPathComponent("index.html"))
        probe.start()
        let deadline = Date().addingTimeInterval(8)
        while !probe.finished, probe.failure == nil, Date() < deadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        guard probe.finished, probe.failure == nil else { fatalError(probe.failure ?? "selection scrolling timed out") }
        print("RENDERER_SELECTION_EDGE_SCROLL=PASS DOWN_UP_STOP=PASS")
    }

    private static func checkMessages(rendererDirectory: URL) {
        let typography = MessageTypographyProbe(rendererURL: rendererDirectory.appendingPathComponent("index.html"))
        typography.start()
        let typographyDeadline = Date().addingTimeInterval(8)
        while !typography.finished, typography.failure == nil, Date() < typographyDeadline {
            RunLoop.current.run(until: Date().addingTimeInterval(0.02))
        }
        guard typography.finished, typography.failure == nil else {
            fatalError(typography.failure ?? "message typography probe timed out")
        }
        print("RENDERER_MESSAGE_TYPOGRAPHY=PASS")
        print("RENDERER_MESSAGE_REFERENCE_LINK=PASS")
    }

    private static func rendererDirectory(arguments: [String]) -> URL? {
        guard let flag = arguments.firstIndex(of: "--renderer-directory"),
              arguments.indices.contains(flag + 1) else { return nil }
        let directory = URL(fileURLWithPath: arguments[flag + 1], isDirectory: true)
        guard FileManager.default.fileExists(atPath: directory.appendingPathComponent("index.html").path) else { return nil }
        return directory
    }
}

/// Checks measured message padding and wrapping in real WebKit; native rows own the rounded background.
@MainActor
private final class MessageTypographyProbe: NSObject, WKNavigationDelegate {
    private let rendererURL: URL
    private var webView: WKWebView?
    private var window: NSWindow?
    var finished = false
    var failure: String?
    private var clickedReference: URL?

    init(rendererURL: URL) { self.rendererURL = rendererURL }

    func start() {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let view = WKWebView(frame: NSRect(x: 0, y: 0, width: 360, height: 200), configuration: configuration)
        view.navigationDelegate = self
        let window = NSWindow(contentRect: view.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.contentView = view
        window.orderFrontRegardless()
        self.window = window
        webView = view
        view.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { @MainActor [weak self, weak webView] in
            guard let self, let webView else { return }
            do {
                _ = try await webView.callAsyncJavaScript("""
                    await window.peerSpecRender('<section class="discussion-transcript native-message-body"><div class="discussion-message-body"><p>A formatted <strong>message</strong> with enough words to wrap naturally while preserving comfortable spacing at different reading sizes.</p><p>Final line remains inside the measured message surface.</p></div></section>', 'typography', {});
                    return true;
                    """, arguments: [:], in: nil, contentWorld: .page)
                var heights: [Int: [Double]] = [:]
                for width in [360, 720] {
                    window?.setContentSize(NSSize(width: CGFloat(width), height: 200))
                    for size in [13, 20, 28] {
                        let metrics = try await webView.callAsyncJavaScript("""
                            document.documentElement.style.fontSize = size + 'px';
                            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                            const root = document.querySelector('#document');
                            const body = document.querySelector('.discussion-message-body');
                            const rootBox = root.getBoundingClientRect();
                            const bodyBox = body.getBoundingClientRect();
                            const style = getComputedStyle(root);
                            return { height: rootBox.height, valid:
                              parseFloat(style.paddingLeft) >= size * 0.8
                              && parseFloat(style.paddingTop) >= size * 0.6
                              && bodyBox.left >= rootBox.left + parseFloat(style.paddingLeft) - 1
                              && bodyBox.bottom <= rootBox.bottom - parseFloat(style.paddingBottom) + 1
                              && root.scrollWidth <= root.clientWidth + 1
                              && getComputedStyle(document.body).backgroundColor === 'rgba(0, 0, 0, 0)' };
                            """, arguments: ["size": size], in: nil, contentWorld: .page) as? [String: Any]
                        guard metrics?["valid"] as? Bool == true, let height = metrics?["height"] as? Double else {
                            failure = "message padding, transparency or unclipped wrapping failed at \(width)px / \(size)px"
                            return
                        }
                        heights[width, default: []].append(height)
                    }
                }
                guard let narrow = heights[360], let wide = heights[720],
                      narrow[0] < narrow[1], narrow[1] < narrow[2],
                      wide[0] < wide[1], wide[1] < wide[2],
                      zip(narrow, wide).allSatisfy({ pair in pair.0 > pair.1 }) else {
                    failure = "message measurement must grow with font size and wrap more at narrower widths"
                    return
                }
                let linksValid = try await webView.callAsyncJavaScript("""
                    await window.peerSpecRender('<p><a href="peerspec-document:///citation/%2Ftmp%2Fspace%20name.md#L723">space name.md:723</a><a href="https://example.com">external</a></p>', 'citations', {});
                    const links = document.querySelectorAll('#document a');
                    if (links.length !== 2 || !links[0].hasAttribute('href') || links[1].hasAttribute('href')) return false;
                    links[0].click();
                    return true;
                    """, arguments: [:], in: nil, contentWorld: .page) as? Bool
                let deadline = Date().addingTimeInterval(2)
                while clickedReference == nil, Date() < deadline {
                    try await Task.sleep(for: .milliseconds(20))
                }
                guard linksValid == true, let clickedReference,
                      clickedReference.path == "/citation//tmp/space name.md",
                      clickedReference.fragment == "L723" else {
                    failure = "sanitized citation must retain its absolute path and line through a real WebKit click"
                    return
                }
                finished = true
                window?.orderOut(nil)
            } catch { failure = "message typography setup failed: \(error.localizedDescription)" }
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        failure = "message renderer failed: \(error.localizedDescription)"
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
        if navigationAction.navigationType == .linkActivated {
            clickedReference = navigationAction.request.url
            return .cancel
        }
        return navigationAction.request.url?.standardizedFileURL.path == rendererURL.standardizedFileURL.path ? .allow : .cancel
    }
}

/// Retains one callback outcome and navigation failure for the bounded driver lifetime.
@MainActor
private final class RendererCallbackProbe: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
    struct Selection {
        let generation: String
        let startSpan: UInt64
        let endSpan: UInt64
        let startOffset: UInt64
        let endOffset: UInt64
        let geometryIsPresent: Bool
    }

    struct Placement {
        let generation: String
        let markerID: String
        let geometryIsPresent: Bool
    }

    struct StartDiscussion {
        let generation: String
        let startSpan: UInt64
        let startOffset: UInt64
        let endSpan: UInt64
        let endOffset: UInt64
        let geometryIsPresent: Bool
    }

    struct InlineSlots {
        struct Slot {
            let id: String
            let y: CGFloat
            let width: CGFloat
            let height: CGFloat
        }
        let generation: String
        let viewportWidth: CGFloat
        let viewportHeight: CGFloat
        let slots: [Slot]
    }

    private let rendererURL: URL
    private var webView: WKWebView?
    private var window: NSWindow?
    var receivedSelection: Selection?
    var receivedPlacement: Placement?
    var placementCount = 0
    var sawPlacementGeometry = false
    var sawFullBlockPlacement = false
    var sawOffscreenBlockPlacement = false
    var sawStableDocumentPlacement = false
    private var documentPlacementY: Double?
    var documentPlacementSamples: [String] = []
    var focusHighlightIsPresent = false
    var receivedInlineSlots: InlineSlots?
    var slotGenerationRefused = false
    var slotFlowReserved = false
    var slotCollapsedFlow = false
    var slotOrderingPreserved = false
    var slotSourceMapsExcluded = false
    var slotMarkupRetained = false
    var listSlotRetainedInListItem = false
    var sawNegativeInlineSlot = false
    var sawSelectionGeometry = false
    var startDiscussions: [StartDiscussion] = []
    var creationDefaultDisabled = false
    var creationGenerationRefused = false
    var creationControlsSeparated = false
    var creationControlsAligned = false
    var discussionMarkersAligned = false
    var creationSlotsExcluded = false
    var creationControlsDescribed = false
    var revealGenerationRefused = false
    var revealUnknownIDRefused = false
    var revealOwnedSlotAccepted = false
    var appearancePreservedSelection = false
    var failure: String?
    var finished = false
    var groupedMarkerIDs: [String]?
    var sawGroupedFocusedPlacement = false

    init(rendererURL: URL) {
        self.rendererURL = rendererURL
    }

    func start() {
        _ = NSApplication.shared
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.add(self, name: "sourceSelection")
        configuration.userContentController.add(self, name: "focusedDiscussionPlacement")
        configuration.userContentController.add(self, name: "inlineSlots")
        configuration.userContentController.add(self, name: "startDiscussion")
        configuration.userContentController.add(self, name: "discussionMarker")
        let webView = WKWebView(frame: NSRect(x: 0, y: 0, width: 800, height: 600), configuration: configuration)
        webView.navigationDelegate = self
        let window = NSWindow(
            contentRect: webView.frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.contentView = webView
        window.orderFrontRegardless()
        self.webView = webView
        self.window = window
        webView.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { @MainActor [weak self, weak webView] in
            guard let self, let webView else { return }
            do {
                let renderState = try await webView.callAsyncJavaScript(
                    """
                    try {
                      window.__rendererDriverMarkup = markup;
                      await window.peerSpecRender(markup, generationID, discussionMarkers);
                      return { rendered: true };
                    } catch (error) {
                      return { rendered: false, error: String(error), stack: error?.stack || "" };
                    }
                    """,
                    arguments: [
                        "markup": "<p data-ps-source=\"0\">Café 🚀</p><p data-ps-source=\"1\">Later source block</p><h2><span data-ps-source=\"2\">Heading </span><strong data-ps-source=\"3\">bold</strong></h2><ul><li><span data-ps-source=\"4\">List </span><em data-ps-source=\"5\">item</em></li></ul><pre data-ps-source=\"6\"><code>let x = 1</code></pre><table><tbody><tr><td><span data-ps-source=\"7\">Cell </span></td><td><span data-ps-source=\"8\">value</span></td></tr></tbody></table><pre data-ps-source=\"9\"><code class=\"language-mermaid\">flowchart TD\nA--&gt;B</code></pre>",
                        "generationID": "41",
                        "discussionMarkers": ["fixture-marker": 0]
                    ], in: nil, contentWorld: .page
                ) as? [String: Any]
                guard renderState?["rendered"] as? Bool == true else {
                    self.failure = "renderer render failed: \(renderState?["error"] as? String ?? "unknown JavaScript error")\n\(renderState?["stack"] as? String ?? "")"
                    return
                }
            } catch {
                self.failure = "renderer render failed: \(error.localizedDescription)"
                return
            }
            do {
                _ = try await webView.callAsyncJavaScript(
                    """
                    const text = document.querySelector('[data-ps-source="0"]').firstChild;
                    const range = document.createRange();
                    range.selectNodeContents(text);
                    window.getSelection().removeAllRanges();
                    window.getSelection().addRange(range);
                    window.scrollTo(0, 0);
                    window.peerSpecSetFocusedDiscussion("fixture-marker");
                    window.__appearanceSource = document.querySelector('[data-ps-source="0"]');
                    window.__appearanceViewport = document.querySelector('.diagram-viewport');
                    window.__appearanceCanvas = document.querySelector('.diagram-canvas');
                    const diagramID = document.querySelector('.mermaid-diagram').dataset.peerSpecDiagramId;
                    window.peerSpecZoomDiagram(diagramID, 2, 0.25, 0.75, "41");
                    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                    window.__appearanceTransform = window.__appearanceCanvas.style.transform;
                    return true;
                    """, arguments: [:], in: nil, contentWorld: .page
                )
                for name in [NSAppearance.Name.aqua, .darkAqua, .aqua] {
                    webView.appearance = NSAppearance(named: name)
                    let expectedDark = name == .darkAqua
                    var matched = false
                    for _ in 0..<30 {
                        matched = try await webView.callAsyncJavaScript(
                            "return matchMedia('(prefers-color-scheme: dark)').matches === expectedDark && window.getSelection()?.toString() === 'Café 🚀' && window.scrollY === 0 && document.querySelector('.mermaid-diagram svg') !== null && document.querySelector('.mermaid-diagram').dataset.peerSpecAppearance === (expectedDark ? 'dark' : 'light') && window.__appearanceSource === document.querySelector('[data-ps-source=\"0\"]') && window.__appearanceViewport === document.querySelector('.diagram-viewport') && window.__appearanceCanvas === document.querySelector('.diagram-canvas') && window.__appearanceCanvas.style.transform === window.__appearanceTransform && document.querySelector('.discussion-marker-focused')?.getAttribute('aria-label') === 'Collapse inline discussion';",
                            arguments: ["expectedDark": expectedDark], in: nil, contentWorld: .page
                        ) as? Bool == true
                        if matched { break }
                        try await Task.sleep(for: .milliseconds(20))
                    }
                    guard matched else { throw CocoaError(.coderInvalidValue) }
                }
                self.appearancePreservedSelection = true
                let creationState = try await webView.callAsyncJavaScript(
                    """
                    const defaultDisabled = document.querySelectorAll('[data-peer-spec-discussion-creation-owned="true"]').length === 0;
                    const enabledOld = window.peerSpecSetDiscussionCreationEnabled(true, "41");
                    const oldControlsPresent = document.querySelectorAll('[data-peer-spec-discussion-creation-owned="true"]').length > 0;
                    await window.peerSpecRender(window.__rendererDriverMarkup, "42", { "fixture-marker": 0 });
                    const resetOnGeneration = document.querySelectorAll('[data-peer-spec-discussion-creation-owned="true"]').length === 0;
                    const staleRefused = window.peerSpecSetDiscussionCreationEnabled(true, "41") === false;
                    const enabledCurrent = window.peerSpecSetDiscussionCreationEnabled(true, "42");
                    return { defaultDisabled, enabledOld, oldControlsPresent, resetOnGeneration, staleRefused, enabledCurrent };
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                ) as? [String: Any]
                guard let creationState else {
                    self.failure = "renderer did not return discussion-creation state"
                    return
                }
                self.creationDefaultDisabled = creationState["defaultDisabled"] as? Bool == true
                    && creationState["enabledOld"] as? Bool == true
                    && creationState["oldControlsPresent"] as? Bool == true
                    && creationState["resetOnGeneration"] as? Bool == true
                    && creationState["enabledCurrent"] as? Bool == true
                self.creationGenerationRefused = creationState["staleRefused"] as? Bool == true
                let slotState = try await webView.callAsyncJavaScript(
                    """
                    const stale = await window.peerSpecSetInlineSlots([], "stale-generation");
                    const accepted = await window.peerSpecSetInlineSlots([
                      { id: "first-slot", spanIndex: 0, height: 260 },
                      { id: "markup-slot", spanIndex: 0, height: 0,
                        markup: "<p data-ps-source=\\\"999\\\">Display-only message</p>" },
                      { id: "second-slot", spanIndex: 0, height: 80 }
                    ], "42");
                    const source = document.querySelector('[data-ps-source="0"]');
                    const later = document.querySelector('[data-ps-source="1"]');
                    const slots = Array.from(document.querySelectorAll('.peer-spec-inline-slot'));
                    const reserved = later.getBoundingClientRect().top >= slots[2].getBoundingClientRect().bottom;
                    const ordered = slots.map(slot => slot.dataset.peerSpecInlineSlotId).join(",")
                      === "first-slot,markup-slot,second-slot";
                    const excluded = document.querySelector('.peer-spec-inline-slot [data-ps-source]') === null;
                    const markupChild = slots[1].firstElementChild;
                    await window.peerSpecSetInlineSlots([
                      { id: "first-slot", spanIndex: 0, height: 180 },
                      { id: "markup-slot", spanIndex: 0, height: 0,
                        markup: "<p data-ps-source=\\\"999\\\">Display-only message</p>" },
                      { id: "second-slot", spanIndex: 0, height: 80 }
                    ], "42");
                    const markupRetained = document.querySelector('[data-peer-spec-inline-slot-id="markup-slot"]').firstElementChild === markupChild;
                    const beforeCollapse = later.getBoundingClientRect().top;
                    await window.peerSpecSetInlineSlots([{ id: "first-slot", spanIndex: 0, height: 0 }], "42");
                    const collapsed = later.getBoundingClientRect().top < beforeCollapse;
                    await window.peerSpecSetInlineSlots([{ id: "list-slot", spanIndex: 4, height: 24 }], "42");
                    const listSlot = document.querySelector('[data-peer-spec-inline-slot-id="list-slot"]');
                    const listSlotInsideListItem = listSlot?.parentElement?.tagName === "LI";
                    await window.peerSpecSetInlineSlots([{ id: "negative-slot", spanIndex: 0, height: 720 }], "42");
                    const creationControls = Array.from(document.querySelectorAll('[data-peer-spec-discussion-creation-owned="true"]'));
                    const creationButtons = Array.from(document.querySelectorAll('button.discussion-start-control'));
                    const sourceMapControl = creationControls.find(control => control.dataset.peerSpecDiscussionCreationFirstSpan === "999");
                    const marker = document.querySelector('.discussion-marker[data-discussion-marker-id="fixture-marker"]');
                    const sourceZeroControl = creationControls.find(control => control.dataset.peerSpecDiscussionCreationFirstSpan === "0");
                    const markerRect = marker?.getBoundingClientRect();
                    const controlRect = sourceZeroControl?.getBoundingClientRect();
                    const separated = !!markerRect && !!controlRect
                      && (controlRect.right <= markerRect.left || markerRect.right <= controlRect.left
                        || controlRect.bottom <= markerRect.top || markerRect.bottom <= controlRect.top);
                    const aligned = new Set(creationButtons.map(control => Math.round(control.getBoundingClientRect().left))).size === 1;
                    const markerAligned = !!markerRect && !!controlRect
                      && Math.round(markerRect.left) === Math.round(controlRect.left);
                    const description = sourceZeroControl?.getAttribute("aria-describedby");
                    const described = typeof description === "string"
                      && document.getElementById(description)?.textContent?.includes("Café") === true;
                    const revealStale = window.peerSpecRevealInlineSlot("negative-slot", "stale-generation") === false;
                    const revealUnknown = window.peerSpecRevealInlineSlot("unknown-slot", "42") === false;
                    const revealOwned = window.peerSpecRevealInlineSlot("negative-slot", "42") === true;
                    const start = span => {
                      document.querySelector(`[data-ps-source="${span}"]`)?.scrollIntoView({ block: "center" });
                      creationControls.find(control => control.dataset.peerSpecDiscussionCreationFirstSpan === String(span))?.click();
                    };
                    [2, 4, 6, 7, 9].forEach(start);
                    return { stale, accepted, reserved, ordered, excluded, markupRetained, collapsed, listSlotInsideListItem,
                      sourceMapControlAbsent: !sourceMapControl, separated, aligned, markerAligned, described, revealStale, revealUnknown, revealOwned };
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                ) as? [String: Any]
                guard let slotState else {
                    self.failure = "renderer did not return inline slot state"
                    return
                }
                self.slotGenerationRefused = slotState["stale"] as? Bool == false && slotState["accepted"] as? Bool == true
                self.slotFlowReserved = slotState["reserved"] as? Bool == true
                self.slotCollapsedFlow = slotState["collapsed"] as? Bool == true
                self.slotOrderingPreserved = slotState["ordered"] as? Bool == true
                self.slotSourceMapsExcluded = slotState["excluded"] as? Bool == true
                self.slotMarkupRetained = slotState["markupRetained"] as? Bool == true
                self.listSlotRetainedInListItem = slotState["listSlotInsideListItem"] as? Bool == true
                self.creationSlotsExcluded = slotState["sourceMapControlAbsent"] as? Bool == true
                self.creationControlsSeparated = slotState["separated"] as? Bool == true
                self.creationControlsAligned = slotState["aligned"] as? Bool == true
                self.discussionMarkersAligned = slotState["markerAligned"] as? Bool == true
                self.creationControlsDescribed = slotState["described"] as? Bool == true
                self.revealGenerationRefused = slotState["revealStale"] as? Bool == true
                self.revealUnknownIDRefused = slotState["revealUnknown"] as? Bool == true
                self.revealOwnedSlotAccepted = slotState["revealOwned"] as? Bool == true
                let discussionScrollPreserved = try await webView.callAsyncJavaScript(
                    """
                    const originalY = window.scrollY;
                    const frame = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                    for (const deleting of [false, true]) {
                      window.peerSpecSetDiscussionMarkers({ "fixture-marker": 0 }, "42");
                      window.peerSpecSetFocusedDiscussion("fixture-marker");
                      window.scrollTo(0, document.scrollingElement.scrollHeight);
                      await frame();
                      const before = window.scrollY;
                      if (deleting) window.peerSpecSetDiscussionMarkers({}, "42");
                      else window.peerSpecSetFocusedDiscussion(null);
                      await frame();
                      if (window.scrollY !== before) return false;
                      window.scrollTo(0, 0);
                      await frame();
                      if (document.getElementById("document").style.paddingBottom !== "") return false;
                    }
                    window.peerSpecSetDiscussionMarkers({ "fixture-marker": 0 }, "42");
                    window.peerSpecSetFocusedDiscussion("fixture-marker");
                    window.scrollTo(0, originalY);
                    await frame();
                    return true;
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                )
                guard discussionScrollPreserved as? Bool == true else {
                    self.failure = "closing/deleting a discussion clamped scroll position or retained unused trailing space"
                    return
                }
                let focusState = try await webView.callAsyncJavaScript(
                    """
                    document.scrollingElement.scrollTop = 0;
                    window.dispatchEvent(new Event("scroll"));
                    window.peerSpecSetFocusedDiscussion(null);
                    const marker = document.querySelector('.discussion-marker[data-discussion-marker-id="fixture-marker"]');
                    const expandable = marker?.getAttribute('aria-label') === 'Expand inline discussion';
                    window.peerSpecSetFocusedDiscussion(markerID);
                    window.requestAnimationFrame(() => window.dispatchEvent(new Event("resize")));
                    await new Promise(resolve => window.requestAnimationFrame(resolve));
                    return expandable
                      && document.querySelector('.discussion-source-focused') !== null
                      && document.querySelector('.discussion-marker-focused[aria-current="true"]')?.getAttribute('aria-label') === 'Collapse inline discussion'
                      && document.querySelector('.discussion-marker-focused svg[aria-hidden="true"]') !== null;
                    """,
                    arguments: ["markerID": "fixture-marker"], in: nil, contentWorld: .page
                )
                self.focusHighlightIsPresent = focusState as? Bool == true
                _ = try await webView.callAsyncJavaScript(
                    """
                    document.scrollingElement.scrollTop = 0;
                    window.dispatchEvent(new Event("scroll"));
                    const text = document.querySelector('[data-ps-source="0"]').firstChild;
                    const range = document.createRange();
                    range.setStart(text, 0);
                    range.setEnd(text, text.length);
                    const selection = window.getSelection();
                    selection.removeAllRanges();
                    selection.addRange(range);
                    document.dispatchEvent(new Event('selectionchange'));
                    const negativeSlot = document.querySelector('[data-peer-spec-inline-slot-id="negative-slot"]');
                    document.scrollingElement.scrollTop = Math.ceil(negativeSlot.getBoundingClientRect().top + 80);
                    window.dispatchEvent(new Event("scroll"));
                    return document.querySelector('[data-ps-source="0"]').getAttribute('data-ps-source');
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                )
                let markersUpdatedInPlace = try await webView.callAsyncJavaScript(
                    """
                    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                    const sourceNode = document.querySelector('[data-ps-source="0"]');
                    const diagram = document.querySelector('.mermaid-diagram svg');
                    const selectedText = window.getSelection().toString();
                    const scrollY = window.scrollY;
                    const staleRejected = !window.peerSpecSetDiscussionMarkers({}, "stale");
                    const stalePreserved = !!document.querySelector('.discussion-marker');
                    const updated = window.peerSpecSetDiscussionMarkers({}, "42");
                    const removed = !document.querySelector('.discussion-marker');
                    const preserved = sourceNode === document.querySelector('[data-ps-source="0"]')
                      && diagram !== null && diagram === document.querySelector('.mermaid-diagram svg')
                      && selectedText === window.getSelection().toString()
                      && window.scrollY === scrollY;
                    window.peerSpecSetDiscussionMarkers({ "fixture-marker": 0 }, "42");
                    window.peerSpecSetFocusedDiscussion("fixture-marker");
                    return staleRejected && stalePreserved && updated && removed && preserved;
                    """,
                    arguments: [:], in: nil, contentWorld: .page
                )
                guard markersUpdatedInPlace as? Bool == true else {
                    self.failure = "discussion deletion replaced source/diagram nodes, selection or scroll position"
                    return
                }
                let grouped = try await webView.callAsyncJavaScript(
                    """
                    const originalScrollY = window.scrollY;
                    window.scrollTo(0, 0);
                    window.peerSpecSetDiscussionMarkers({ "fixture-marker": 0, "second": 0, "third": 0,
                      "heading-a": 2, "heading-b": 3 }, "42");
                    const markers = [...document.querySelectorAll('.discussion-marker')];
                    const first = markers.find(marker => marker.dataset.discussionMarkerId === "fixture-marker");
                    const grouped = markers.length === 2 && first.querySelector('.discussion-marker-count').textContent === "3"
                      && first.getAttribute('aria-label').includes('3 discussions')
                      && !first.hasAttribute('aria-haspopup');
                    const source = document.querySelector('[data-ps-source="0"]');
                    const top = source.getBoundingClientRect().top;
                    const allFocusable = ['fixture-marker', 'second', 'third'].every(id =>
                      window.peerSpecSetFocusedDiscussion(id) && first.classList.contains('discussion-marker-focused'));
                    first.click();
                    window.peerSpecSetFocusedDiscussion("fixture-marker");
                    const groupedPlus = !window.peerSpecStartDiscussionOnFocusedBlock("fixture-marker", "stale")
                      && window.peerSpecStartDiscussionOnFocusedBlock("fixture-marker", "42");
                    await new Promise(resolve => window.requestAnimationFrame(resolve));
                    window.peerSpecSetFocusedDiscussion("second");
                    window.peerSpecSetDiscussionMarkers({ "second": 0 }, "42");
                    const remaining = document.querySelector('.discussion-marker');
                    const reduced = remaining.dataset.discussionMarkerId === 'second'
                      && !remaining.querySelector('.discussion-marker-count')
                      && !remaining.hasAttribute('aria-haspopup')
                      && remaining.classList.contains('discussion-marker-focused');
                    const singlePlus = window.peerSpecStartDiscussionOnFocusedBlock("second", "42");
                    const stable = source === document.querySelector('[data-ps-source="0"]')
                      && source.getBoundingClientRect().top === top;
                    window.peerSpecSetDiscussionMarkers({ "fixture-marker": 0 }, "42");
                    window.peerSpecSetFocusedDiscussion("fixture-marker");
                    window.scrollTo(0, originalScrollY);
                    return grouped && allFocusable && reduced && stable && groupedPlus && singlePlus;
                    """, arguments: [:], in: nil, contentWorld: .page
                )
                guard grouped as? Bool == true else {
                    self.failure = "same-passage discussion grouping, focus, or deletion failed"
                    return
                }
                let revealed = try await webView.callAsyncJavaScript(
                    """
                    const source = document.querySelector('[data-ps-source="0"]');
                    window.scrollTo(0, 150);
                    const before = window.scrollY;
                    const stale = !window.peerSpecFocusDiscussion("fixture-marker", "stale", true)
                      && window.scrollY === before;
                    const first = window.peerSpecFocusDiscussion("fixture-marker", "42", true);
                    const firstY = window.scrollY;
                    window.scrollTo(0, 150);
                    const second = window.peerSpecFocusDiscussion("fixture-marker", "42", true);
                    return stale && first && second && window.scrollY === firstY
                      && Math.abs(source.getBoundingClientRect().top) < 2;
                    """, arguments: [:], in: nil, contentWorld: .page
                )
                guard revealed as? Bool == true else {
                    self.failure = "explicit repeated discussion reveal or stale-generation rejection failed"
                    return
                }
                let cardRevealed = try await webView.callAsyncJavaScript(
                    """
                    const source = document.querySelector('[data-ps-source="0"]');
                    const originalHeight = source.style.minHeight;
                    source.style.minHeight = '1400px';
                    window.scrollTo(0, 0);
                    const before = window.scrollY;
                    const stale = !window.peerSpecRevealDiscussionCard("fixture-marker", "stale", 240, window.innerHeight)
                      && window.scrollY === before;
                    const opened = window.peerSpecRevealDiscussionCard("fixture-marker", "42", 240, window.innerHeight);
                    const bottom = source.getBoundingClientRect().bottom + 8 + 240;
                    const visible = bottom <= window.innerHeight - 7 && bottom - 240 >= 0 && window.scrollY > before;
                    const after = window.scrollY;
                    window.peerSpecRevealDiscussionCard("fixture-marker", "42", 240, window.innerHeight);
                    const stable = window.scrollY === after;
                    source.style.minHeight = originalHeight;
                    return stale && opened && visible && stable;
                    """, arguments: [:], in: nil, contentWorld: .page)
                guard cardRevealed as? Bool == true else {
                    self.failure = "large-block comment reveal, already-visible stability or stale rejection failed"
                    return
                }
                self.finished = true
            } catch {
                self.failure = "renderer selection setup failed: \(error.localizedDescription)"
            }
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        failure = "renderer shell failed: \(error.localizedDescription)"
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let body = message.body as? [String: Any], let generation = body["generation"] as? String else {
            failure = "renderer emitted an invalid callback payload"
            return
        }
        switch message.name {
        case "discussionMarker":
            guard generation == "42", body["markerID"] as? String == "fixture-marker",
                  body["geometry"] is [String: Any] else {
                failure = "grouped discussion marker lost its generation or geometry"
                return
            }
            groupedMarkerIDs = body["markerIDs"] as? [String]
        case "sourceSelection":
            guard let selection = body["selection"] as? [String: Any],
                  let startSpan = selection["startSpan"] as? NSNumber,
                  let endSpan = selection["endSpan"] as? NSNumber,
                  let startOffset = selection["startOffset"] as? NSNumber,
                  let endOffset = selection["endOffset"] as? NSNumber else {
                failure = "renderer emitted an invalid selection payload"
                return
            }
            let selectionPayload = Selection(
                generation: generation,
                startSpan: startSpan.uint64Value,
                endSpan: endSpan.uint64Value,
                startOffset: startOffset.uint64Value,
                endOffset: endOffset.uint64Value,
                geometryIsPresent: body["geometry"] is [String: Any]
            )
            receivedSelection = selectionPayload
            if selectionPayload.generation == "42", selectionPayload.startSpan == 0, selectionPayload.endSpan == 0,
               selectionPayload.startOffset == 0, selectionPayload.endOffset == 7, selectionPayload.geometryIsPresent {
                sawSelectionGeometry = true
            }
        case "focusedDiscussionPlacement":
            guard let markerID = body["markerID"] as? String else {
                failure = "renderer emitted a focused placement without its marker identity"
                return
            }
            if markerID == "fixture-marker",
               let markerIDs = body["markerIDs"] as? [String],
               markerIDs == ["fixture-marker", "second", "third"] {
                sawGroupedFocusedPlacement = true
            }
            receivedPlacement = Placement(
                generation: generation,
                markerID: markerID,
                geometryIsPresent: body["geometry"] is [String: Any]
            )
            if receivedPlacement?.geometryIsPresent == true { sawPlacementGeometry = true }
            if let inline = body["inlineGeometry"] as? [String: Any],
               let x = inline["x"] as? NSNumber, let y = inline["y"] as? NSNumber,
               let width = inline["width"] as? NSNumber {
                if x.doubleValue < 0.25 && width.doubleValue > 0.5 { sawFullBlockPlacement = true }
                if y.doubleValue < 0 { sawOffscreenBlockPlacement = true }
                if let documentY = inline["documentY"] as? NSNumber,
                   inline["documentX"] is NSNumber,
                   inline["documentWidth"] is NSNumber,
                   inline["documentHeight"] is NSNumber,
                   inline["viewportWidth"] is NSNumber,
                   inline["scrollX"] is NSNumber,
                   inline["scrollY"] is NSNumber {
                    documentPlacementSamples.append("\(generation):\(documentY.doubleValue)")
                    if let previous = documentPlacementY, abs(previous - documentY.doubleValue) < 0.5 {
                        sawStableDocumentPlacement = true
                    }
                    documentPlacementY = documentY.doubleValue
                }
            }
            placementCount += 1
        case "inlineSlots":
            guard let viewportWidth = body["viewportWidth"] as? NSNumber,
                  let viewportHeight = body["viewportHeight"] as? NSNumber,
                  let payloadSlots = body["slots"] as? [[String: Any]] else {
                failure = "renderer emitted invalid inline slot geometry"
                return
            }
            let slots = payloadSlots.compactMap { slot -> InlineSlots.Slot? in
                guard let id = slot["id"] as? String,
                      let y = slot["y"] as? NSNumber,
                      let width = slot["width"] as? NSNumber,
                      let height = slot["height"] as? NSNumber else { return nil }
                return InlineSlots.Slot(id: id, y: y.doubleValue, width: width.doubleValue, height: height.doubleValue)
            }
            guard slots.count == payloadSlots.count else {
                failure = "renderer emitted malformed inline slot geometry"
                return
            }
            receivedInlineSlots = InlineSlots(
                generation: generation,
                viewportWidth: viewportWidth.doubleValue,
                viewportHeight: viewportHeight.doubleValue,
                slots: slots
            )
            sawNegativeInlineSlot = slots.contains { $0.y < 0 }
        case "startDiscussion":
            guard let selection = body["selection"] as? [String: Any],
                  let startSpan = selection["startSpan"] as? NSNumber,
                  let startOffset = selection["startOffset"] as? NSNumber,
                  let endSpan = selection["endSpan"] as? NSNumber,
                  let endOffset = selection["endOffset"] as? NSNumber else {
                failure = "renderer emitted an invalid discussion-start payload"
                return
            }
            startDiscussions.append(StartDiscussion(
                generation: generation,
                startSpan: startSpan.uint64Value,
                startOffset: startOffset.uint64Value,
                endSpan: endSpan.uint64Value,
                endOffset: endOffset.uint64Value,
                geometryIsPresent: body["geometry"] is [String: Any]
            ))
        default:
            failure = "renderer emitted an unexpected callback"
        }
    }
}

/// Exercises edge-drag selection against real layout, including direction reversal and release cleanup.
@MainActor private final class SelectionScrollingProbe: NSObject, WKNavigationDelegate {
    let rendererURL: URL
    var window: NSWindow?
    var finished = false
    var failure: String?
    init(rendererURL: URL) { self.rendererURL = rendererURL }
    func start() {
        let web = WKWebView(frame: NSRect(x: 0, y: 0, width: 700, height: 400))
        web.navigationDelegate = self
        let window = NSWindow(contentRect: web.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.contentView = web
        window.orderFrontRegardless()
        self.window = window
        web.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
    }
    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { @MainActor in
            do {
                let result = try await webView.callAsyncJavaScript("""
                    await peerSpecRender(Array.from({length:100}, (_, i) => `<p><span data-ps-source="${i}">Paragraph ${i} with enough source text to select and scroll.</span></p>`).join(''), 'edge-scroll', {});
                    await new Promise(resolve => requestAnimationFrame(resolve));
                    const text = document.querySelector('[data-ps-source="0"]').firstChild;
                    const selection = getSelection();
                    selection.setBaseAndExtent(text, 0, text, 8);
                    text.parentElement.dispatchEvent(new PointerEvent('pointerdown', {bubbles:true, pointerId:1, button:0, buttons:1, clientX:110, clientY:40}));
                    document.dispatchEvent(new PointerEvent('pointermove', {bubbles:true, pointerId:1, buttons:1, clientX:180, clientY:innerHeight-1}));
                    await new Promise(resolve => setTimeout(resolve, 350));
                    const down = scrollY, selected = selection.toString().length;
                    document.dispatchEvent(new PointerEvent('pointermove', {bubbles:true, pointerId:1, buttons:1, clientX:180, clientY:1}));
                    await new Promise(resolve => setTimeout(resolve, 140));
                    const up = scrollY;
                    document.dispatchEvent(new PointerEvent('pointerup', {bubbles:true, pointerId:1, buttons:0}));
                    await new Promise(resolve => setTimeout(resolve, 100));
                    const stopped = scrollY;
                    await new Promise(resolve => setTimeout(resolve, 100));
                    return {down, up, stopped, final:scrollY, selected, anchor:selection.anchorNode === text};
                    """, arguments: [:], in: nil, contentWorld: .page) as? [String: Any]
                guard let down = result?["down"] as? Double, down > 50,
                      let up = result?["up"] as? Double, up < down,
                      result?["stopped"] as? Double == result?["final"] as? Double,
                      (result?["selected"] as? Int ?? 0) > 8,
                      result?["anchor"] as? Bool == true else {
                    failure = "Selection edge scrolling failed: \(String(describing: result))"; return
                }
                finished = true
            } catch { failure = error.localizedDescription }
        }
    }
}
