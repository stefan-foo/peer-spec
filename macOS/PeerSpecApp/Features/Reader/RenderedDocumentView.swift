import WebKit
import AppKit
import SwiftUI

/// Hosts the contained packaged renderer and reports renderer limitations without replacing native navigation.
struct RenderedDocumentView: View {
    let html: String
    let revision: String
    let requestedOutline: OutlineRequest?
    let generation: UInt64
    @Binding var position: CGPoint
    var zoom: Binding<CGFloat> = .constant(1)
    let assetLoader: @MainActor (ReaderAssetRequest, UInt64) async throws -> AssetData
    let documentLink: @MainActor (String, String?, UInt64) -> Void
    var selectionChanged: @MainActor (RenderedSelection?, RenderedDiscussionGeometry?, UInt64) -> Void = { _, _, _ in }
    var discussionMarkers: [RenderedDiscussionMarker] = []
    var tabLayout: InlineDiscussionTabLayout = .arrows
    var markerSelected: @MainActor (String, RenderedDiscussionGeometry?, UInt64) -> Void = { _, _, _ in }
    var tabSelected: @MainActor (String, UInt64) -> Void = { _, _ in }
    var focusedDiscussion: ConversationSession? = nil
    var showsFocusedDiscussionCard = true
    var discussionRevealID: UUID? = nil
    var focusedDiscussionGeometry: RenderedDiscussionGeometry? = nil
    var dismissFocusedDiscussion: @MainActor () -> Void = {}
    var detachFocusedDiscussion: @MainActor (ConversationSession) -> Void = { _ in }
    var revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)? = nil
    var requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)? = nil

    var sourceSnapshot: DocumentSnapshot? = nil
    var discussionSessions: [ConversationSession] = []
    var outstandingProposals: [ProposalSummary]? = nil

    var startDiscussion: (@MainActor (RenderedSelection, RenderedDiscussionGeometry?, UInt64) -> Void)? = nil
    var repairDiagram: (@MainActor (UInt32, String, UInt64) -> Void)? = nil

    var contentHeightChanged: @MainActor (CGFloat) -> Void = { _ in }
    var scrollOverview: ReaderScrollOverview? = nil
    var verticalScrollOwner: ReaderVerticalScrollOwner = .webContent
    var discussionMessageID: String? = nil

    @State private var rendererFailure: String?

    var body: some View {
        if let rendererURL = Self.rendererURL {
            ZStack(alignment: .top) {
                ContainedWebReader(
                    rendererURL: rendererURL,
                    html: html,
                    revision: revision,
                    requestedOutline: requestedOutline,
                    generation: generation,
                    position: $position,
                    zoom: zoom,
                    assetLoader: assetLoader,
                    documentLink: documentLink,
                    selectionChanged: selectionChanged,
                    discussionMarkers: discussionMarkers,
                    tabLayout: tabLayout,
                    markerSelected: markerSelected,
                    tabSelected: tabSelected,
                    focusedDiscussion: focusedDiscussion,
                    showsFocusedDiscussionCard: showsFocusedDiscussionCard,
                    discussionRevealID: discussionRevealID,
                    focusedDiscussionGeometry: focusedDiscussionGeometry,
                    dismissFocusedDiscussion: dismissFocusedDiscussion,
                    detachFocusedDiscussion: detachFocusedDiscussion,
                    revealFocusedDiscussionAnchor: revealFocusedDiscussionAnchor,
                    requestFocusedDiscussionReattachment: requestFocusedDiscussionReattachment,
                    onFailure: { rendererFailure = $0 },
                    sourceSnapshot: sourceSnapshot,
                    discussionSessions: discussionSessions,
                    outstandingProposals: outstandingProposals,
                    startDiscussion: startDiscussion,
                    repairDiagram: repairDiagram,
                    contentHeightChanged: contentHeightChanged,
                    scrollOverview: scrollOverview,
                    verticalScrollOwner: verticalScrollOwner,
                    discussionMessageID: discussionMessageID
                )
                if let rendererFailure {
                    Label(rendererFailure, systemImage: "exclamationmark.triangle.fill")
                        .font(.callout)
                        .padding(10)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
                        .padding()
                        .accessibilityIdentifier("renderer-error")
                }
            }
        } else {
            ContentUnavailableView(
                "Renderer Unavailable",
                systemImage: "doc.richtext",
                description: Text("The signed app bundle does not contain Renderer/index.html. Exact source remains available in the Source tab.")
            )
        }
    }

    private static var rendererURL: URL? {
        guard let resources = Bundle.main.resourceURL else { return nil }
        let url = resources
            .appendingPathComponent("Renderer", isDirectory: true)
            .appendingPathComponent("index.html", isDirectory: false)
        let shim = RendererWebKitHost.shimURL(rendererURL: url)
        return FileManager.default.fileExists(atPath: url.path) && FileManager.default.fileExists(atPath: shim.path) ? url : nil
    }
}

/// Native WebKit host for the shared renderer. The renderer (`renderer/`) posts messages through
/// `window.peerSpecHost.post(name, payload)` and maps its scheme-neutral references through the shim's
/// URL functions; this host supplies both by injecting `hosts/webkit.js` from the packaged Renderer
/// directory, after a script that defines `window.peerSpecProtocol` from the bundled `protocol.json`. The
/// shim forwards each message to the `WKScriptMessageHandler` registered under the same name. Both are
/// `WKUserScript`s, so the renderer's content security policy does not apply to them.
enum RendererWebKitHost {
    /// Location of the shim inside the packaged Renderer directory.
    static func shimURL(rendererURL: URL) -> URL {
        rendererURL.deletingLastPathComponent()
            .appendingPathComponent("hosts", isDirectory: true)
            .appendingPathComponent("webkit.js", isDirectory: false)
    }

    /// Main-frame user scripts, in injection order, that define `window.peerSpecProtocol` and
    /// `window.peerSpecHost` before any renderer script runs.
    /// - Throws: The file read error when the packaged shim is missing or unreadable.
    @MainActor
    static func userScripts(rendererURL: URL, rendererProtocol: RendererProtocol) throws -> [WKUserScript] {
        let shim = try String(contentsOf: shimURL(rendererURL: rendererURL), encoding: .utf8)
        return [rendererProtocol.definitionScript, shim].map {
            WKUserScript(source: $0, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        }
    }
}

/// App-owned decoration identity for a current, already verified inline attachment.
struct RenderedDiscussionMarker: Hashable {
    let id: String
    let spanIndex: Int
    var endSpanIndex: Int? = nil
}

/// A bounded renderer viewport rectangle used solely to attach a native discussion popover.
struct RenderedDiscussionGeometry: Equatable {
    let x: CGFloat
    let y: CGFloat
    let width: CGFloat
    let height: CGFloat

    /// Renderer coordinates start at the viewport top; AppKit views may use either vertical orientation.
    func rect(in bounds: NSRect, isFlipped: Bool) -> NSRect? {
        guard bounds.width > 0, bounds.height > 0,
              x >= 0, y >= 0, width > 0, height > 0,
              x + width <= 1, y + height <= 1 else { return nil }
        let rect = NSRect(
            x: bounds.minX + x * bounds.width,
            y: bounds.minY + (isFlipped ? y : 1 - y - height) * bounds.height,
            width: width * bounds.width,
            height: height * bounds.height
        ).intersection(bounds)
        guard rect.width >= 4, rect.height >= 4 else { return nil }
        return rect
    }
}

/// Document-space source bounds and measured WebKit viewport offset for a native discussion.
struct RenderedDiscussionPlacement: Equatable {
    let documentX: CGFloat
    let documentY: CGFloat
    let width: CGFloat
    let height: CGFloat
    let viewportWidth: CGFloat
    let scrollX: CGFloat
    let scrollY: CGFloat

    func rect(in bounds: NSRect) -> NSRect? {
        guard bounds.width > 0, viewportWidth > 0, width > 0, height > 0 else { return nil }
        let scale = bounds.width / viewportWidth
        guard scale.isFinite, scale > 0 else { return nil }
        return NSRect(
            x: bounds.minX + (documentX - scrollX) * scale,
            y: bounds.minY + (documentY - scrollY) * scale,
            width: width * scale,
            height: height * scale
        )
    }
}

/// Owns one AppKit popover while the WebKit reader supplies only a bounded attachment rectangle.
@MainActor
final class InlineDiscussionPopoverPresenter: NSObject, NSPopoverDelegate {
    private let popover = NSPopover()
    private var displayedDiscussionID: String?
    private var dismissAction: @MainActor () -> Void
    private var isProgrammaticDismissal = false

    init(dismiss: @escaping @MainActor () -> Void) {
        dismissAction = dismiss
        super.init()
        // Reading or zooming the source must not dismiss its active discussion.
        popover.behavior = .applicationDefined
        popover.delegate = self
    }

    func present(
        session: ConversationSession,
        relativeTo rect: NSRect,
        in view: NSView,
        dismiss: @escaping @MainActor () -> Void,
        detach: @escaping @MainActor (ConversationSession) -> Void,
        revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?,
        requestReattachment: (@MainActor (ConversationSession) -> Void)?
    ) {
        dismissAction = dismiss
        if displayedDiscussionID != session.id {
            let controller = NSViewController()
            controller.view = NSHostingView(
                rootView: InlineDiscussionPopover(
                    session: session,
                    dismiss: dismiss,
                    detach: { detach(session) },
                    revealAnchor: revealAnchor,
                    requestReattachment: requestReattachment
                )
                .frame(width: 440)
                .frame(minHeight: 360, idealHeight: 600, maxHeight: 720)
            )
            popover.contentViewController = controller
            popover.contentSize = NSSize(width: 440, height: 600)
            displayedDiscussionID = session.id
        }
        if !popover.isShown { isProgrammaticDismissal = false }
        // Prefer the space inside the reader instead of putting a block-edge dialog beyond its window.
        let edge: NSRectEdge = rect.midX > view.bounds.midX ? .minX : .maxX
        popover.show(relativeTo: rect, of: view, preferredEdge: edge)
    }

    func dismiss() {
        guard popover.isShown else { return }
        isProgrammaticDismissal = true
        popover.performClose(nil)
    }

    func popoverDidClose(_ notification: Notification) {
        guard !isProgrammaticDismissal else { return }
        dismissAction()
    }
}

/// Configures a nonpersistent renderer with a bounded selection-only callback; it grants no actions.
private struct ContainedWebReader: NSViewRepresentable {
    let rendererURL: URL
    let html: String
    let revision: String
    let requestedOutline: OutlineRequest?
    let generation: UInt64
    @Binding var position: CGPoint
    @Binding var zoom: CGFloat
    let assetLoader: @MainActor (ReaderAssetRequest, UInt64) async throws -> AssetData
    let documentLink: @MainActor (String, String?, UInt64) -> Void
    let selectionChanged: @MainActor (RenderedSelection?, RenderedDiscussionGeometry?, UInt64) -> Void
    let discussionMarkers: [RenderedDiscussionMarker]
    let tabLayout: InlineDiscussionTabLayout
    let markerSelected: @MainActor (String, RenderedDiscussionGeometry?, UInt64) -> Void
    let tabSelected: @MainActor (String, UInt64) -> Void
    let focusedDiscussion: ConversationSession?
    var showsFocusedDiscussionCard = true
    var discussionRevealID: UUID? = nil
    let focusedDiscussionGeometry: RenderedDiscussionGeometry?
    let dismissFocusedDiscussion: @MainActor () -> Void
    let detachFocusedDiscussion: @MainActor (ConversationSession) -> Void
    let revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)?
    let requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)?
    let onFailure: @MainActor (String?) -> Void

    let sourceSnapshot: DocumentSnapshot?
    let discussionSessions: [ConversationSession]
    var outstandingProposals: [ProposalSummary]? = nil

    let startDiscussion: (@MainActor (RenderedSelection, RenderedDiscussionGeometry?, UInt64) -> Void)?
    let repairDiagram: (@MainActor (UInt32, String, UInt64) -> Void)?

    var contentHeightChanged: @MainActor (CGFloat) -> Void = { _ in }
    var scrollOverview: ReaderScrollOverview? = nil
    var verticalScrollOwner: ReaderVerticalScrollOwner = .webContent
    var discussionMessageID: String? = nil

    func makeCoordinator() -> Coordinator {
        let coordinator = Coordinator(
            position: $position,
            assetLoader: assetLoader,
            documentLink: documentLink,
            selectionChanged: selectionChanged,
            markerSelected: markerSelected,
            tabSelected: tabSelected,
            focusedDiscussion: focusedDiscussion,
            focusedDiscussionGeometry: focusedDiscussionGeometry,
            dismissFocusedDiscussion: dismissFocusedDiscussion,
            detachFocusedDiscussion: detachFocusedDiscussion,
            revealFocusedDiscussionAnchor: revealFocusedDiscussionAnchor,
            requestFocusedDiscussionReattachment: requestFocusedDiscussionReattachment,
            onFailure: onFailure
        )
        coordinator.discussionRevealID = discussionRevealID
        coordinator.showsFocusedDiscussionCard = showsFocusedDiscussionCard
        coordinator.sourceSnapshot = sourceSnapshot
        coordinator.discussionSessions = discussionSessions
        coordinator.outstandingProposals = outstandingProposals
        coordinator.tabLayout = tabLayout
        coordinator.startDiscussion = startDiscussion
        coordinator.repairDiagram = repairDiagram
        coordinator.contentHeightChanged = contentHeightChanged
        coordinator.scrollOverview = scrollOverview
        return coordinator
    }

    func makeNSView(context: Context) -> InlineReaderHost {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.defaultWebpagePreferences.allowsContentJavaScript = true
        configuration.setURLSchemeHandler(context.coordinator.assetHandler, forURLScheme: ReaderAssetRequest.scheme)
        do {
            let rendererProtocol = try RendererProtocol.load(rendererURL: rendererURL)
            context.coordinator.rendererProtocol = rendererProtocol
            for script in try RendererWebKitHost.userScripts(rendererURL: rendererURL, rendererProtocol: rendererProtocol) {
                configuration.userContentController.addUserScript(script)
            }
        } catch {
            let message = "The renderer host bridge could not load: \(error.localizedDescription)"
            let report = onFailure
            Task { @MainActor in report(message) }
        }
        configuration.userContentController.add(context.coordinator, name: "contentHeight")
        configuration.userContentController.add(context.coordinator, name: "scrollOverview")
        configuration.userContentController.add(context.coordinator, name: "sourceSelection")
        configuration.userContentController.add(context.coordinator, name: "discussionMarker")
        configuration.userContentController.add(context.coordinator, name: "focusedDiscussionPlacement")
        configuration.userContentController.add(context.coordinator, name: "inlineSlots")
        configuration.userContentController.add(context.coordinator, name: "startDiscussion")
        configuration.userContentController.add(context.coordinator, name: "repairDiagram")
        configuration.userContentController.add(context.coordinator, name: "diagramViewports")

        let webView = MagnifyingWebReader(frame: .zero, configuration: configuration)
        webView.allowsMagnification = true
        webView.magnification = zoom
        webView.magnificationChanged = { zoom = $0 }
        webView.navigationDelegate = context.coordinator
        webView.uiDelegate = context.coordinator
        webView.setValue(false, forKey: "drawsBackground")
        let host = InlineReaderHost(webView: webView)
        host.verticalScrollOwner = verticalScrollOwner
        host.discussionMessageID = discussionMessageID
        webView.attach(to: host)
        context.coordinator.inlineFlow.attach(host)
        context.coordinator.configureDiagramMagnification(on: webView)
        context.coordinator.install(
            webView: webView,
            rendererURL: rendererURL,
            html: html,
            revision: revision,
            requestedOutline: requestedOutline,
            discussionMarkers: discussionMarkers,
            generation: generation
        )
        context.coordinator.installScrollOverview()
        return host
    }

    func updateNSView(_ host: InlineReaderHost, context: Context) {
        host.verticalScrollOwner = verticalScrollOwner
        host.discussionMessageID = discussionMessageID
        let webView = host.webView
        if let reader = webView as? MagnifyingWebReader {
            reader.magnificationChanged = { zoom = $0 }
            if !reader.isHandlingDocumentMagnification, abs(reader.magnification - zoom) > 0.001 {
                reader.magnification = zoom
            }
        } else if abs(webView.magnification - zoom) > 0.001 {
            webView.magnification = zoom
        }
        context.coordinator.position = $position
        context.coordinator.assetLoader = assetLoader
        context.coordinator.documentLink = documentLink
        context.coordinator.selectionChanged = selectionChanged
        context.coordinator.markerSelected = markerSelected
        context.coordinator.tabSelected = tabSelected
        context.coordinator.focusedDiscussion = focusedDiscussion
        context.coordinator.showsFocusedDiscussionCard = showsFocusedDiscussionCard
        context.coordinator.discussionRevealID = discussionRevealID
        context.coordinator.focusedDiscussionGeometry = focusedDiscussionGeometry
        context.coordinator.dismissFocusedDiscussion = dismissFocusedDiscussion
        context.coordinator.detachFocusedDiscussion = detachFocusedDiscussion
        context.coordinator.revealFocusedDiscussionAnchor = revealFocusedDiscussionAnchor
        context.coordinator.requestFocusedDiscussionReattachment = requestFocusedDiscussionReattachment
        context.coordinator.onFailure = onFailure
        context.coordinator.sourceSnapshot = sourceSnapshot
        context.coordinator.discussionSessions = discussionSessions
        context.coordinator.outstandingProposals = outstandingProposals
        context.coordinator.tabLayout = tabLayout
        context.coordinator.startDiscussion = startDiscussion
        context.coordinator.repairDiagram = repairDiagram
        context.coordinator.contentHeightChanged = contentHeightChanged
        context.coordinator.scrollOverview = scrollOverview
        context.coordinator.update(
            webView: webView,
            rendererURL: rendererURL,
            html: html,
            revision: revision,
            requestedOutline: requestedOutline,
            discussionMarkers: discussionMarkers,
            generation: generation
        )
        context.coordinator.updateInlineFlow(in: webView)
    }

    static func dismantleNSView(_ host: InlineReaderHost, coordinator: Coordinator) {
        let webView = host.webView
        coordinator.capturePosition(from: webView)
        coordinator.cancel()
        webView.stopLoading()
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "contentHeight")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "scrollOverview")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "sourceSelection")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "discussionMarker")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "focusedDiscussionPlacement")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "inlineSlots")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "startDiscussion")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "repairDiagram")
        webView.configuration.userContentController.removeScriptMessageHandler(forName: "diagramViewports")
    }

    /// Owns one reader generation, navigation policy and saved presentation position.
    @MainActor
    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandler {
        var discussionRevealID: UUID?
        private var revealedDiscussionID: UUID?
        private var synchronizedCardVisibility: Bool?
        private var lastPlacementSequence: UInt64 = 0
        var scrollOverview: ReaderScrollOverview?
        private let scrollOwner = UUID()
        private var pendingScrollRequest: ReaderScrollOverview.ScrollRequest?
        private var scrollTask: Task<Void, Never>?
        var contentHeightChanged: @MainActor (CGFloat) -> Void = { _ in }
        var position: Binding<CGPoint>
        var assetLoader: @MainActor (ReaderAssetRequest, UInt64) async throws -> AssetData
        var documentLink: @MainActor (String, String?, UInt64) -> Void
        var selectionChanged: @MainActor (RenderedSelection?, RenderedDiscussionGeometry?, UInt64) -> Void
        var markerSelected: @MainActor (String, RenderedDiscussionGeometry?, UInt64) -> Void
        var tabSelected: @MainActor (String, UInt64) -> Void
        var focusedDiscussion: ConversationSession?
        var showsFocusedDiscussionCard = true
        var tabLayout: InlineDiscussionTabLayout = .arrows
        var focusedDiscussionGeometry: RenderedDiscussionGeometry?
        var dismissFocusedDiscussion: @MainActor () -> Void
        var detachFocusedDiscussion: @MainActor (ConversationSession) -> Void
        var revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)?
        var requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)?
        var onFailure: @MainActor (String?) -> Void
        var sourceSnapshot: DocumentSnapshot?
        var discussionSessions: [ConversationSession] = []
        var outstandingProposals: [ProposalSummary]? = nil
        var startDiscussion: (@MainActor (RenderedSelection, RenderedDiscussionGeometry?, UInt64) -> Void)?
        var repairDiagram: (@MainActor (UInt32, String, UInt64) -> Void)?
        private var creationCapability: (generation: UInt64, enabled: Bool)?
        /// The protocol the renderer was configured with; nil when it could not be loaded, in which case
        /// every renderer message is rejected visibly.
        var rendererProtocol: RendererProtocol?
        let assetHandler: ReaderAssetSchemeHandler

        private var rendererURL: URL?
        private var revision = ""
        private var html = ""
        private var generation: UInt64 = 0
        private var requestedOutline: OutlineRequest?
        private var discussionMarkers: [RenderedDiscussionMarker] = []
        private var didLoadShell = false
        private var didCaptureValidationReader = false
        private var observer: NSObjectProtocol?
        let inlineFlow = ReaderInlineFlow()
        private weak var webView: WKWebView?
        private var focusedPlacementID: String?
        private var suppliedFocusedGeometry: RenderedDiscussionGeometry?
        private var inlineDiscussionPlacement: RenderedDiscussionPlacement?
        private var focusedBlockDiscussionIDs: [String] = []
        private var liveFocusedGeometry: RenderedDiscussionGeometry?
        private var usesLiveFocusedGeometry = false
        private var hasObservedFocusedMarker = false

        init(
            position: Binding<CGPoint>,
            assetLoader: @escaping @MainActor (ReaderAssetRequest, UInt64) async throws -> AssetData,
            documentLink: @escaping @MainActor (String, String?, UInt64) -> Void,
            selectionChanged: @escaping @MainActor (RenderedSelection?, RenderedDiscussionGeometry?, UInt64) -> Void,
            markerSelected: @escaping @MainActor (String, RenderedDiscussionGeometry?, UInt64) -> Void,
            tabSelected: @escaping @MainActor (String, UInt64) -> Void,
            focusedDiscussion: ConversationSession?,
            focusedDiscussionGeometry: RenderedDiscussionGeometry?,
            dismissFocusedDiscussion: @escaping @MainActor () -> Void,
            detachFocusedDiscussion: @escaping @MainActor (ConversationSession) -> Void,
            revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)?,
            requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)?,
            onFailure: @escaping @MainActor (String?) -> Void
        ) {
            self.position = position
            self.assetLoader = assetLoader
            self.documentLink = documentLink
            self.selectionChanged = selectionChanged
            self.markerSelected = markerSelected
            self.tabSelected = tabSelected
            self.focusedDiscussion = focusedDiscussion
            self.focusedDiscussionGeometry = focusedDiscussionGeometry
            self.dismissFocusedDiscussion = dismissFocusedDiscussion
            self.detachFocusedDiscussion = detachFocusedDiscussion
            self.revealFocusedDiscussionAnchor = revealFocusedDiscussionAnchor
            self.requestFocusedDiscussionReattachment = requestFocusedDiscussionReattachment
            self.onFailure = onFailure
            assetHandler = ReaderAssetSchemeHandler(load: assetLoader)
        }

        func install(
            webView: WKWebView,
            rendererURL: URL,
            html: String,
            revision: String,
            requestedOutline: OutlineRequest?,
            discussionMarkers: [RenderedDiscussionMarker],
            generation: UInt64
        ) {
            self.webView = webView
            creationCapability = nil
            self.rendererURL = rendererURL
            self.html = html
            self.revision = revision
            self.requestedOutline = requestedOutline
            self.discussionMarkers = discussionMarkers
            invalidateMissingFocusedMarker()
            self.generation = generation
            (webView as? MagnifyingWebReader)?.resetDiagramPresentation(generation: generation)
            assetHandler.update(generation: generation, load: assetLoader)
            webView.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
        }

        func update(
            webView: WKWebView,
            rendererURL: URL,
            html: String,
            revision: String,
            requestedOutline: OutlineRequest?,
            discussionMarkers: [RenderedDiscussionMarker],
            generation: UInt64
        ) {
            assetHandler.update(generation: generation, load: assetLoader)
            if self.rendererURL != rendererURL {
                didLoadShell = false
                install(
                    webView: webView,
                    rendererURL: rendererURL,
                    html: html,
                    revision: revision,
                    requestedOutline: requestedOutline,
                    discussionMarkers: discussionMarkers,
                    generation: generation
                )
                return
            }
            if self.revision != revision || self.html != html || self.generation != generation {
                scrollOverview?.reset(owner: scrollOwner)
                self.revision = revision
                self.html = html
                self.generation = generation
                lastPlacementSequence = 0
                focusedBlockDiscussionIDs = []
                (webView as? MagnifyingWebReader)?.resetDiagramPresentation(generation: generation)
                self.requestedOutline = requestedOutline
                self.discussionMarkers = discussionMarkers
                invalidateMissingFocusedMarker()
                if didLoadShell { render(html: html, in: webView, preservingReadingPosition: true) }
            } else if self.discussionMarkers != discussionMarkers {
                self.discussionMarkers = discussionMarkers
                invalidateMissingFocusedMarker()
                if didLoadShell { updateDiscussionMarkers(in: webView) }
            } else if self.requestedOutline != requestedOutline {
                self.requestedOutline = requestedOutline
                reveal(request: requestedOutline, in: webView)
            }
            synchronizeFocusedPlacement(in: webView)
        }

        func cancel() {
            scrollOverview?.remove(owner: scrollOwner)
            scrollTask?.cancel()
            pendingScrollRequest = nil
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            assetHandler.cancelAll()
            inlineFlow.cancel()
            webView = nil
        }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            guard message.frameInfo.isMainFrame,
                  message.frameInfo.request.url?.standardizedFileURL == rendererURL?.standardizedFileURL else { return }
            let name = message.name
            guard let rendererProtocol else {
                reject(name, reason: "the renderer protocol is not loaded")
                return
            }
            guard rendererProtocol.messageNames.contains(name) else {
                reject(name, reason: "it is not defined in the renderer protocol")
                return
            }
            guard let body = message.body as? [String: Any],
                  let generationText = body["generation"] as? String else {
                reject(name, reason: "its payload is not an object with a generation")
                return
            }
            // A message from an earlier generation is superseded, not invalid.
            guard generationText == String(generation) else { return }
            if case .rejected(let reason) = handle(name, body: body, limits: rendererProtocol.limits) {
                reject(name, reason: reason)
            }
        }

        /// What the reader did with a valid-generation renderer message.
        private enum MessageDisposition {
            case accepted
            /// The message was well formed but no longer applies to the reader's current state.
            case superseded
            /// The message broke the protocol or the reader's invariants; the reason is shown, never silent.
            case rejected(String)
        }

        /// Reports a rejected message (S-10): through the reader's failure path and the renderer console.
        private func reject(_ name: String, reason: String) {
            let description = "The reader rejected a \(name) message from the renderer: \(reason)."
            onFailure(description)
            guard let webView, let function = rendererProtocol?.diagnostics.rejectedMessageFunction else { return }
            Task { @MainActor [weak self] in
                do {
                    _ = try await webView.callAsyncJavaScript(
                        "return window[functionName](messageName, reason)",
                        arguments: ["functionName": function, "messageName": name, "reason": reason],
                        in: nil,
                        contentWorld: .page
                    )
                } catch {
                    self?.onFailure("\(description) The renderer console could not be notified: \(error.localizedDescription)")
                }
            }
        }

        private func handle(
            _ name: String,
            body: [String: Any],
            limits: RendererProtocol.Limits
        ) -> MessageDisposition {
            if name == "scrollOverview" {
                guard let scrollOverview else { return .superseded }
                guard let offset = limits.measurement(body["offset"]),
                      let viewport = limits.measurement(body["viewport"]),
                      let height = limits.measurement(body["height"]),
                      let raw = body["markers"] as? [String: Any] else {
                    return .rejected("its scroll measurements are missing or out of range")
                }
                // Markers the reader no longer shows belong to an earlier state of the document.
                let allowed = Set(discussionMarkers.map(\.id))
                guard raw.count <= allowed.count, raw.keys.allSatisfy(allowed.contains) else { return .superseded }
                var markers: [String: ClosedRange<CGFloat>] = [:]
                for (id, value) in raw {
                    guard let bounds = value as? [String: Any],
                          let start = limits.measurement(bounds["start"]),
                          let end = limits.measurement(bounds["end"]),
                          start >= 0, end >= start, end <= 1 else {
                        return .rejected("a discussion marker extent is missing or out of range")
                    }
                    markers[id] = start...end
                }
                scrollOverview.update(owner: scrollOwner, offset: offset, viewport: viewport,
                    height: height, markers: markers,
                    acknowledging: (body["requestID"] as? String).flatMap(UUID.init(uuidString:)))
                return .accepted
            }
            if name == "contentHeight" {
                guard let height = limits.measurement(body["height"]) else {
                    return .rejected("its height is missing or out of range")
                }
                // An empty transcript measures zero; there is nothing to size.
                guard height > 0 else { return .superseded }
                contentHeightChanged(height)
                return .accepted
            }
            if name == "startDiscussion" {
                guard let startDiscussion, let snapshot = sourceSnapshot, snapshot.revision == revision else {
                    return .superseded
                }
                guard let selection = Self.renderedSelection(body["selection"], limits: limits),
                      selection.startSpan <= selection.endSpan,
                      Int(selection.endSpan) < snapshot.sourceSpans.count else {
                    return .rejected("its selection is invalid for the displayed document")
                }
                startDiscussion(selection, Self.geometry(body["geometry"]), generation)
                return .accepted
            }
            if name == "repairDiagram" {
                guard let repairDiagram, let snapshot = sourceSnapshot, snapshot.revision == revision else {
                    return .superseded
                }
                guard let span = Self.coordinate(body["sourceSpan"], maximum: limits.maximumSpanIndex),
                      Int(span) < snapshot.sourceSpans.count,
                      let error = body["error"] as? String,
                      !error.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                      error.utf8.count <= limits.maximumRepairErrorBytes else {
                    return .rejected("its diagram location or error text is invalid")
                }
                repairDiagram(UInt32(span), error, generation)
                return .accepted
            }
            if name == "inlineSlots" {
                return inlineFlow.receiveGeometry(body, limits: limits)
                    ? .accepted : .rejected("its slot geometry is missing or out of range")
            }
            if name == "diagramViewports" {
                guard let reader = webView as? MagnifyingWebReader else { return .superseded }
                guard let diagramViewports = Self.diagramViewports(body, limits: limits) else {
                    return .rejected("its diagram geometry is missing or out of range")
                }
                reader.updateDiagramViewports(
                    diagramViewports.diagrams,
                    viewportSize: diagramViewports.viewportSize,
                    generation: generation
                )
                return .accepted
            }
            if name == "discussionMarker" {
                guard let markerID = body["markerID"] as? String,
                      markerID.utf8.count <= limits.maximumIdentifierBytes,
                      let markerIDs = body["markerIDs"] as? [String],
                      !markerIDs.isEmpty, markerIDs.first == markerID,
                      Set(markerIDs).count == markerIDs.count,
                      markerIDs.allSatisfy({ $0.utf8.count <= limits.maximumIdentifierBytes }) else {
                    return .rejected("its marker or marker group is missing, empty, repeated or too long")
                }
                // Markers the reader no longer shows belong to an earlier state of the document.
                guard markerIDs.count <= discussionMarkers.count,
                      markerIDs.allSatisfy({ id in discussionMarkers.contains { $0.id == id } }) else {
                    return .superseded
                }
                let geometry = Self.geometry(body["geometry"])
                let sessions = discussionSessions.filter { markerIDs.contains($0.id) }
                guard sessions.count == markerIDs.count, let first = sessions.first else { return .superseded }
                let choice = focusedDiscussion.flatMap { markerIDs.contains($0.id) ? $0.id : nil } ?? first.id
                markerSelected(choice, geometry, generation)
                return .accepted
            }
            if name == "focusedDiscussionPlacement" {
                guard let sequence = Self.coordinate(body["sequence"], maximum: limits.maximumPlacementSequence) else {
                    return .rejected("its sequence number is missing or out of range")
                }
                guard sequence > lastPlacementSequence else { return .superseded }
                lastPlacementSequence = sequence
                guard let markerID = body["markerID"] as? String,
                      markerID.utf8.count <= limits.maximumIdentifierBytes,
                      let markerIDs = body["markerIDs"] as? [String],
                      markerIDs.contains(markerID),
                      Set(markerIDs).count == markerIDs.count,
                      markerIDs.allSatisfy({ $0.utf8.count <= limits.maximumIdentifierBytes }) else {
                    return .rejected("its marker or marker group is missing, repeated or too long")
                }
                // Markers the reader no longer shows belong to an earlier state of the document.
                guard markerID == focusedPlacementID,
                      discussionMarkers.contains(where: { $0.id == markerID }),
                      markerIDs.count <= discussionMarkers.count,
                      markerIDs.allSatisfy({ id in discussionMarkers.contains { $0.id == id } }) else {
                    return .superseded
                }
                focusedBlockDiscussionIDs = markerIDs
                hasObservedFocusedMarker = true
                usesLiveFocusedGeometry = true
                liveFocusedGeometry = Self.geometry(body["geometry"])
                inlineDiscussionPlacement = Self.inlinePlacement(body["inlineGeometry"], limits: limits)
                if let webView { updateInlineFlow(in: webView) }
                return .accepted
            }
            guard name == "sourceSelection" else {
                return .rejected("no handler in the reader accepts it")
            }
            if body["selection"] is NSNull {
                selectionChanged(nil, nil, generation)
                return .accepted
            }
            guard let selection = Self.renderedSelection(body["selection"], limits: limits) else {
                return .rejected("its selection is missing or out of range")
            }
            selectionChanged(selection, Self.geometry(body["geometry"]), generation)
            return .accepted
        }

        private static func renderedSelection(_ body: Any?, limits: RendererProtocol.Limits) -> RenderedSelection? {
            guard let value = body as? [String: Any],
                  let startSpan = coordinate(value["startSpan"], maximum: limits.maximumSpanIndex),
                  let endSpan = coordinate(value["endSpan"], maximum: limits.maximumSpanIndex),
                  let startOffset = coordinate(value["startOffset"], maximum: limits.maximumTextOffset),
                  let endOffset = coordinate(value["endOffset"], maximum: limits.maximumTextOffset) else { return nil }
            return RenderedSelection(startSpan: UInt32(startSpan), startOffset: startOffset,
                                     endSpan: UInt32(endSpan), endOffset: endOffset)
        }

        private static func coordinate(_ value: Any?, maximum: UInt64) -> UInt64? {
            guard let number = value as? NSNumber,
                  CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
            let raw = number.doubleValue
            guard raw.isFinite, raw >= 0, raw <= Double(maximum), raw.rounded(.towardZero) == raw else { return nil }
            return UInt64(raw)
        }

        /// Presentation-only document bounds remain stable while the native scroll view moves.
        private static func inlinePlacement(_ value: Any?, limits: RendererProtocol.Limits) -> RenderedDiscussionPlacement? {
            guard let value = value as? [String: Any],
                  let documentX = limits.measurement(value["documentX"]),
                  let documentY = limits.measurement(value["documentY"]),
                  let width = limits.measurement(value["documentWidth"]),
                  let height = limits.measurement(value["documentHeight"]),
                  let viewportWidth = limits.measurement(value["viewportWidth"]),
                  let scrollX = limits.measurement(value["scrollX"]),
                  let scrollY = limits.measurement(value["scrollY"]),
                  width > 0, height > 0, viewportWidth > 0 else { return nil }
            return RenderedDiscussionPlacement(
                documentX: documentX,
                documentY: documentY,
                width: width,
                height: height,
                viewportWidth: viewportWidth,
                scrollX: scrollX,
                scrollY: scrollY
            )
        }

        private static func geometry(_ value: Any?) -> RenderedDiscussionGeometry? {
            guard let value = value as? [String: Any],
                  let x = decimal(value["x"]), let y = decimal(value["y"]),
                  let width = decimal(value["width"]), let height = decimal(value["height"]),
                  x >= 0, y >= 0, width > 0, height > 0,
                  x + width <= 1, y + height <= 1 else { return nil }
            return RenderedDiscussionGeometry(x: x, y: y, width: width, height: height)
        }

        private static func decimal(_ value: Any?) -> CGFloat? {
            guard let number = value as? NSNumber,
                  CFGetTypeID(number) != CFBooleanGetTypeID() else { return nil }
            let raw = number.doubleValue
            guard raw.isFinite, raw >= 0, raw <= 1 else { return nil }
            return CGFloat(raw)
        }

        /// Decodes bounded renderer diagram geometry for native presentation controls only.
        private static func diagramViewports(
            _ body: [String: Any],
            limits: RendererProtocol.Limits
        ) -> (viewportSize: CGSize, diagrams: [ReaderDiagramViewport])? {
            guard let viewportWidth = limits.measurement(body["viewportWidth"]),
                  let viewportHeight = limits.measurement(body["viewportHeight"]),
                  viewportWidth > 0, viewportHeight > 0,
                  let values = body["diagrams"] as? [[String: Any]],
                  values.count <= limits.maximumDiagramViewports else { return nil }
            var identifiers = Set<String>()
            var diagrams: [ReaderDiagramViewport] = []
            diagrams.reserveCapacity(values.count)
            for value in values {
                guard let id = value["id"] as? String,
                      !id.isEmpty, id.utf8.count <= limits.maximumIdentifierBytes,
                      identifiers.insert(id).inserted,
                      let x = limits.measurement(value["x"]),
                      let y = limits.measurement(value["y"]),
                      let width = limits.measurement(value["width"]),
                      let height = limits.measurement(value["height"]),
                      let scale = limits.measurement(value["scale"]),
                      width > 0, height > 0,
                      scale >= limits.minimumDiagramScale, scale <= limits.maximumDiagramScale else { continue }
                diagrams.append(ReaderDiagramViewport(
                    id: id,
                    rect: CGRect(x: x, y: y, width: width, height: height),
                    scale: scale
                ))
            }
            return (CGSize(width: viewportWidth, height: viewportHeight), diagrams)
        }

        /// Configures renderer-only diagram presentation APIs after the native reader is attached.
        func configureDiagramMagnification(on webView: MagnifyingWebReader) {
            webView.applyDiagramZoom = { [weak self, weak webView] request in
                guard let self, let webView,
                      self.webView === webView,
                      self.didLoadShell,
                      request.generation == self.generation else { return false }
                do {
                    let applied = try await webView.callAsyncJavaScript(
                        "return window.peerSpecZoomDiagram(diagramID, factor, anchorX, anchorY, generationID)",
                        arguments: [
                            "diagramID": request.id,
                            "factor": Double(request.factor),
                            "anchorX": Double(request.anchorX),
                            "anchorY": Double(request.anchorY),
                            "generationID": String(request.generation)
                        ],
                        in: nil,
                        contentWorld: .page
                    )
                    return self.generation == request.generation && applied as? Bool == true
                } catch {
                    guard self.generation == request.generation else { return false }
                    self.onFailure("The diagram could not zoom: \(error.localizedDescription)")
                    return false
                }
            }
            webView.resetDiagramZoom = { [weak self, weak webView] id, requestedGeneration in
                guard let self, let webView,
                      self.webView === webView,
                      self.didLoadShell,
                      requestedGeneration == self.generation else { return false }
                do {
                    let reset = try await webView.callAsyncJavaScript(
                        "return window.peerSpecResetDiagram(diagramID, generationID)",
                        arguments: ["diagramID": id, "generationID": String(requestedGeneration)],
                        in: nil,
                        contentWorld: .page
                    )
                    return self.generation == requestedGeneration && reset as? Bool == true
                } catch {
                    guard self.generation == requestedGeneration else { return false }
                    self.onFailure("The diagram could not return to its fitted size: \(error.localizedDescription)")
                    return false
                }
            }
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            didLoadShell = true
            render(html: html, in: webView)
            updateInlineFlow(in: webView)
        }

        func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
            onFailure("The packaged renderer failed to load: \(error.localizedDescription)")
        }

        func webView(
            _ webView: WKWebView,
            decidePolicyFor navigationAction: WKNavigationAction
        ) async -> WKNavigationActionPolicy {
            guard let url = navigationAction.request.url else { return .cancel }
            if url.isFileURL, url.standardizedFileURL.path == rendererURL?.standardizedFileURL.path {
                return .allow
            }
            if url.scheme == "peerspec-document", navigationAction.navigationType == .linkActivated {
                let path = url.path.drop(while: { $0 == "/" }).description
                guard !path.isEmpty else {
                    onFailure("The document link has no inventory path.")
                    return .cancel
                }
                documentLink(path, url.fragment(percentEncoded: false), generation)
                return .cancel
            }
            if navigationAction.navigationType == .linkActivated {
                onFailure("External links are unavailable in the local reader.")
            }
            return .cancel
        }

        func webView(
            _ webView: WKWebView,
            createWebViewWith configuration: WKWebViewConfiguration,
            for navigationAction: WKNavigationAction,
            windowFeatures: WKWindowFeatures
        ) -> WKWebView? {
            onFailure("The local reader does not open new web windows.")
            return nil
        }

        /// Coalesces continuous knob tracking into at most one in-flight renderer command.
        func installScrollOverview() {
            scrollOverview?.install(owner: scrollOwner) { [weak self] request in
                guard let self else { return }
                self.pendingScrollRequest = request
                guard self.scrollTask == nil else { return }
                let requestedGeneration = self.generation
                self.scrollTask = Task { @MainActor [weak self] in
                    guard let self else { return }
                    defer { self.scrollTask = nil }
                    while !Task.isCancelled, self.generation == requestedGeneration,
                          let request = self.pendingScrollRequest, let webView = self.webView {
                        self.pendingScrollRequest = nil
                        do {
                            let accepted = try await webView.callAsyncJavaScript(
                                "return window.peerSpecScrollOverview(value, generationID, requestID)",
                                arguments: ["value": Double(request.value), "generationID": String(requestedGeneration),
                                    "requestID": request.id.uuidString],
                                in: nil, contentWorld: .page)
                            if accepted as? Bool != true {
                                self.scrollOverview?.failScroll(owner: self.scrollOwner, requestID: request.id)
                            }
                        } catch {
                            self.scrollOverview?.failScroll(owner: self.scrollOwner, requestID: request.id)
                            if !Task.isCancelled { self.onFailure("The document could not scroll: \(error.localizedDescription)") }
                            break
                        }
                    }
                }
            }
        }

        func capturePosition(from webView: WKWebView) {
            let documentPosition = position
            Task { @MainActor [webView] in
                do {
                    let value = try await webView.callAsyncJavaScript(
                        "return [window.scrollX, window.scrollY]",
                        arguments: [:],
                        in: nil,
                        contentWorld: .page
                    )
                    if let offsets = value as? [Double], offsets.count == 2 {
                        documentPosition.wrappedValue = CGPoint(x: offsets[0], y: offsets[1])
                    }
                } catch {
                    return
                }
            }
        }

        /// Updates discussion affordances without replacing source nodes or rerendering diagrams.
        private func updateDiscussionMarkers(in webView: WKWebView) {
            let requestedGeneration = generation
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, self.generation == requestedGeneration else { return }
                do {
                    _ = try await webView.callAsyncJavaScript(
                        "window.peerSpecSetOverviewScrolling(overviewEnabled, endSpans); return window.peerSpecSetDiscussionMarkers(markers, generationID)",
                        arguments: [
                            "overviewEnabled": scrollOverview != nil,
                            "endSpans": Dictionary(uniqueKeysWithValues: discussionMarkers.map { ($0.id, $0.endSpanIndex ?? $0.spanIndex) }),
                            "markers": Dictionary(uniqueKeysWithValues: discussionMarkers.map {
                                ($0.id, $0.spanIndex)
                            }),
                            "generationID": String(requestedGeneration)
                        ],
                        in: nil, contentWorld: .page
                    )
                } catch {
                    guard self.generation == requestedGeneration else { return }
                    self.onFailure("Discussion markers could not update: \(error.localizedDescription)")
                }
            }
        }

        private func render(
            html: String,
            in webView: WKWebView,
            preservingReadingPosition: Bool = false
        ) {
            onFailure(nil)
            let savedPosition = position.wrappedValue
            let requestedGeneration = generation
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, self.generation == requestedGeneration else { return }
                do {
                    _ = try await webView.callAsyncJavaScript(
                        "window.peerSpecSetOverviewScrolling(overviewEnabled, endSpans); return window.peerSpecRender(markup, generationID, discussionMarkers, preservePosition, savedPosition)",
                        arguments: [
                            "overviewEnabled": scrollOverview != nil,
                            "endSpans": Dictionary(uniqueKeysWithValues: discussionMarkers.map { ($0.id, $0.endSpanIndex ?? $0.spanIndex) }),
                            "markup": html,
                            "generationID": String(requestedGeneration),
                            "preservePosition": preservingReadingPosition,
                            "savedPosition": ["x": Double(savedPosition.x), "y": Double(savedPosition.y)],
                            "discussionMarkers": Dictionary(uniqueKeysWithValues: discussionMarkers.map {
                                ($0.id, $0.spanIndex)
                            })
                        ],
                        in: nil,
                        contentWorld: .page
                    )
                    guard self.generation == requestedGeneration else { return }
                    // Rendering restores scroll after asynchronous diagram work; explicit discussion navigation wins.
                    if !preservingReadingPosition { self.revealedDiscussionID = nil }
                    self.reveal(request: self.requestedOutline, in: webView)
                    self.synchronizeFocusedPlacement(in: webView, forceRendererUpdate: true)
                    self.updateInlineFlow(in: webView)
                    await self.captureValidationReaderIfRequested(
                        from: webView,
                        generation: requestedGeneration
                    )
                } catch {
                    guard self.generation == requestedGeneration else { return }
                    self.onFailure("The document could not be rendered: \(error.localizedDescription)")
                }
            }
        }

        func updateInlineFlow(in webView: WKWebView) {
            synchronizeDiscussionCreation(in: webView)
            if let host = webView.superview as? InlineReaderHost {
                let attached = discussionMarkers.contains { $0.id == focusedDiscussion?.id }
                let openingID = focusedDiscussion?.id
                let openingGeneration = generation
                host.discussionOverlay.revealOpeningCard = { [weak self, weak webView] height in
                    Task { @MainActor [weak self, weak webView] in
                        guard let self, let webView, let openingID,
                              self.generation == openingGeneration,
                              self.focusedDiscussion?.id == openingID else { return }
                        do {
                            _ = try await webView.callAsyncJavaScript(
                                "return window.peerSpecRevealDiscussionCard(markerID, generationID, height, viewportHeight)",
                                arguments: ["markerID": openingID, "generationID": String(openingGeneration),
                                            "height": Double(height), "viewportHeight": Double(webView.bounds.height)],
                                in: nil, contentWorld: .page)
                        } catch {
                            self.onFailure("The comment box could not be revealed: \(error.localizedDescription)")
                        }
                    }
                }
                host.discussionOverlay.update(
                    session: didLoadShell && attached && showsFocusedDiscussionCard ? focusedDiscussion : nil,
                    placement: inlineDiscussionPlacement,
                    generation: generation,
                    dismiss: dismissFocusedDiscussion,
                    detach: detachFocusedDiscussion,
                    revealAnchor: revealFocusedDiscussionAnchor,
                    requestReattachment: requestFocusedDiscussionReattachment,
                    blockSessions: discussionSessions.filter { focusedBlockDiscussionIDs.contains($0.id) },
                    tabLayout: tabLayout,
                    selectDiscussion: { [weak self] id in
                        guard let self, self.focusedBlockDiscussionIDs.contains(id),
                              self.discussionMarkers.contains(where: { $0.id == id }) else { return }
                        self.tabSelected(id, self.generation)
                    },
                    addDiscussion: { [weak self] in
                        self?.startDiscussionOnFocusedBlock()
                    }
                )
            }
            inlineFlow.update(
                snapshot: sourceSnapshot,
                discussionSessions: discussionSessions,
                outstandingProposals: outstandingProposals,
                generation: generation,
                ready: didLoadShell,
                failure: onFailure
            )
        }

        /// Only a source-document host enables block creation; message and preview readers stay inert.
        private func synchronizeDiscussionCreation(in webView: WKWebView) {
            guard didLoadShell else { creationCapability = nil; return }
            let enabled = startDiscussion != nil && sourceSnapshot?.revision == revision
                && sourceSnapshot?.sourceSpans.isEmpty == false
            let capability = (generation: generation, enabled: enabled)
            if let current = creationCapability, current == capability { return }
            creationCapability = capability
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView else { return }
                do {
                    let accepted = try await webView.callAsyncJavaScript(
                        "return window.peerSpecSetDiscussionCreationEnabled(enabled, generationID)",
                        arguments: ["enabled": enabled, "generationID": String(capability.generation)],
                        in: nil, contentWorld: .page
                    )
                    if accepted as? Bool != true, let current = creationCapability, current == capability {
                        creationCapability = nil
                    }
                } catch {
                    guard generation == capability.generation else { return }
                    creationCapability = nil
                    onFailure("Discussion controls could not update: \(error.localizedDescription)")
                }
            }
        }

        /// Reuses the renderer's existing block-creation control and core-validated source selection.
        private func startDiscussionOnFocusedBlock() {
            guard let webView, didLoadShell, let markerID = focusedDiscussion?.id,
                  focusedBlockDiscussionIDs.contains(markerID), startDiscussion != nil,
                  sourceSnapshot?.revision == revision else {
                onFailure("This source block is not available for a new discussion.")
                return
            }
            let requestedGeneration = generation
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, self.webView === webView,
                      self.generation == requestedGeneration,
                      self.focusedDiscussion?.id == markerID else { return }
                do {
                    let started = try await webView.callAsyncJavaScript(
                        "return window.peerSpecStartDiscussionOnFocusedBlock(markerID, generationID)",
                        arguments: ["markerID": markerID, "generationID": String(requestedGeneration)],
                        in: nil, contentWorld: .page
                    )
                    if started as? Bool != true {
                        self.onFailure("This source block is not available for a new discussion.")
                    }
                } catch {
                    self.onFailure("A new discussion could not start: \(error.localizedDescription)")
                }
            }
        }

        /// Keeps the popover tied to a renderer-owned marker rectangle without making it source authority.
        private func synchronizeFocusedPlacement(in webView: WKWebView, forceRendererUpdate: Bool = false) {
            let discussionID = focusedDiscussion?.id
            let changedDiscussion = focusedPlacementID != discussionID
            let changedCardVisibility = synchronizedCardVisibility != showsFocusedDiscussionCard
            let changedGeometry = suppliedFocusedGeometry != focusedDiscussionGeometry
            let staysOnBlock = changedDiscussion && discussionID.map { focusedBlockDiscussionIDs.contains($0) } == true
            if changedDiscussion || changedGeometry {
                if changedDiscussion && !staysOnBlock {
                    inlineDiscussionPlacement = nil
                    focusedBlockDiscussionIDs = []
                }
                focusedPlacementID = discussionID
                suppliedFocusedGeometry = focusedDiscussionGeometry
                liveFocusedGeometry = focusedDiscussionGeometry
                usesLiveFocusedGeometry = false
                hasObservedFocusedMarker = discussionID.map { id in
                    discussionMarkers.contains(where: { $0.id == id })
                } ?? false
            }
            let needsReveal = discussionRevealID != nil && discussionRevealID != revealedDiscussionID
                && discussionID.map { id in discussionMarkers.contains { $0.id == id } } == true
            guard didLoadShell, changedDiscussion || changedCardVisibility || forceRendererUpdate || needsReveal else { return }
            synchronizedCardVisibility = showsFocusedDiscussionCard
            let reserveScrollSpace = showsFocusedDiscussionCard
            let revealID = discussionRevealID
            let requestedGeneration = generation
            let markerID: Any = discussionID ?? NSNull()
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, self.webView === webView,
                      self.generation == requestedGeneration, self.focusedDiscussion?.id == discussionID else { return }
                do {
                    let accepted = try await webView.callAsyncJavaScript(
                        "return window.peerSpecFocusDiscussion(markerID, generationID, reveal, reserveScrollSpace)",
                        arguments: ["markerID": markerID, "reveal": needsReveal, "generationID": String(requestedGeneration),
                                    "reserveScrollSpace": reserveScrollSpace],
                        in: nil,
                        contentWorld: .page
                    )
                    if accepted as? Bool == true, self.generation == requestedGeneration, needsReveal {
                        self.revealedDiscussionID = revealID
                    }
                } catch {
                    return
                }
            }
        }

        /// Clears presentation-only geometry once its formerly verified marker no longer exists in this renderer generation.
        private func invalidateMissingFocusedMarker() {
            guard hasObservedFocusedMarker,
                  let focusedPlacementID,
                  !discussionMarkers.contains(where: { $0.id == focusedPlacementID }) else { return }
            hasObservedFocusedMarker = false
            usesLiveFocusedGeometry = true
            liveFocusedGeometry = nil
        }

        private func captureValidationReaderIfRequested(
            from webView: WKWebView,
            generation requestedGeneration: UInt64
        ) async {
            let arguments = CommandLine.arguments
            guard !didCaptureValidationReader,
                  generation == requestedGeneration,
                  let snapshotPath = Self.argumentValue(
                      "--validation-reader-snapshot",
                      arguments: arguments
                  ),
                  snapshotPath.hasPrefix("/") else { return }
            didCaptureValidationReader = true

            do {
                let value = try await webView.callAsyncJavaScript(
                    "return JSON.stringify({text: document.querySelector('#document')?.innerText ?? '', htmlLength: document.querySelector('#document')?.innerHTML.length ?? 0, svgCount: document.querySelectorAll('#document svg').length})",
                    arguments: [:],
                    in: nil,
                    contentWorld: .page
                )
                guard generation == requestedGeneration else { return }
                let renderedText = value as? String ?? ""
                if let domPath = Self.argumentValue("--validation-reader-dom", arguments: arguments),
                   domPath.hasPrefix("/") {
                    try renderedText.write(
                        toFile: URL(fileURLWithPath: domPath).standardizedFileURL.path,
                        atomically: true,
                        encoding: .utf8
                    )
                    print("PEER_SPEC_VALIDATION_READER_DOM=\(domPath)")
                }

                let image = try await webView.takeSnapshot(configuration: nil)
                guard generation == requestedGeneration,
                      let tiff = image.tiffRepresentation,
                      let bitmap = NSBitmapImageRep(data: tiff),
                      let png = bitmap.representation(using: .png, properties: [:]) else {
                    throw CocoaError(.fileWriteUnknown)
                }
                let destination = URL(fileURLWithPath: snapshotPath).standardizedFileURL
                try png.write(to: destination, options: .atomic)
                print("PEER_SPEC_VALIDATION_READER_SNAPSHOT=\(destination.path)")
            } catch {
                print("PEER_SPEC_VALIDATION_READER_ERROR=\(error.localizedDescription)")
            }

            if arguments.contains("--quit-after-validation") {
                NSApp.terminate(nil)
            }
        }

        private static func argumentValue(_ option: String, arguments: [String]) -> String? {
            guard let index = arguments.firstIndex(of: option) else { return nil }
            let valueIndex = arguments.index(after: index)
            guard arguments.indices.contains(valueIndex) else { return nil }
            return arguments[valueIndex]
        }

        private func reveal(request: OutlineRequest?, in webView: WKWebView) {
            guard let request, didLoadShell else { return }
            let requestedGeneration = generation
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, self.generation == requestedGeneration else { return }
                do {
                    _ = try await webView.callAsyncJavaScript(
                        "return window.peerSpecRevealAnchor(anchor)",
                        arguments: ["anchor": request.anchor],
                        in: nil,
                        contentWorld: .page
                    )
                } catch {
                    guard self.generation == requestedGeneration else { return }
                    self.onFailure("The outline location is unavailable: \(error.localizedDescription)")
                }
            }
        }
    }
}

/// Serves the displayed document's images from the Rust inventory to WebKit for one reader generation.
/// A request must parse as a `ReaderAssetRequest`; the loader verifies the revision it names.
@MainActor
private final class ReaderAssetSchemeHandler: NSObject, WKURLSchemeHandler {
    typealias Loader = @MainActor (ReaderAssetRequest, UInt64) async throws -> AssetData

    private var load: Loader
    private var generation: UInt64 = 0
    private var requests: [ObjectIdentifier: Task<Void, Never>] = [:]

    init(load: @escaping Loader) {
        self.load = load
    }

    func update(generation: UInt64, load: @escaping Loader) {
        if self.generation != generation { cancelAll() }
        self.generation = generation
        self.load = load
    }

    func webView(_ webView: WKWebView, start urlSchemeTask: WKURLSchemeTask) {
        let id = ObjectIdentifier(urlSchemeTask as AnyObject)
        guard let url = urlSchemeTask.request.url, let request = ReaderAssetRequest(url: url) else {
            urlSchemeTask.didFailWithError(URLError(.unsupportedURL))
            return
        }
        let generation = generation
        requests[id] = Task { [weak self] in
            guard let self else { return }
            do {
                let asset = try await load(request, generation)
                guard !Task.isCancelled, generation == self.generation else {
                    self.requests[id] = nil
                    return
                }
                let data = Data(asset.bytes)
                let response = URLResponse(
                    url: url,
                    mimeType: asset.mimeType,
                    expectedContentLength: data.count,
                    textEncodingName: nil
                )
                urlSchemeTask.didReceive(response)
                urlSchemeTask.didReceive(data)
                urlSchemeTask.didFinish()
            } catch is CancellationError {
                self.requests[id] = nil
                return
            } catch {
                guard !Task.isCancelled else {
                    self.requests[id] = nil
                    return
                }
                urlSchemeTask.didFailWithError(error)
            }
            self.requests[id] = nil
        }
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: WKURLSchemeTask) {
        let id = ObjectIdentifier(urlSchemeTask as AnyObject)
        requests[id]?.cancel()
        requests[id] = nil
    }

    func cancelAll() {
        requests.values.forEach { $0.cancel() }
        requests.removeAll()
    }
}
