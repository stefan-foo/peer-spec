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
    let assetLoader: @MainActor (String, UInt64) async throws -> AssetData
    let documentLink: @MainActor (String, String?, UInt64) -> Void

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
                    assetLoader: assetLoader,
                    documentLink: documentLink,
                    onFailure: { rendererFailure = $0 }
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
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }
}

/// Configures a nonpersistent WKWebView with no privileged message bridge.
private struct ContainedWebReader: NSViewRepresentable {
    let rendererURL: URL
    let html: String
    let revision: String
    let requestedOutline: OutlineRequest?
    let generation: UInt64
    @Binding var position: CGPoint
    let assetLoader: @MainActor (String, UInt64) async throws -> AssetData
    let documentLink: @MainActor (String, String?, UInt64) -> Void
    let onFailure: @MainActor (String?) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(
            position: $position,
            assetLoader: assetLoader,
            documentLink: documentLink,
            onFailure: onFailure
        )
    }

    func makeNSView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.defaultWebpagePreferences.allowsContentJavaScript = true
        configuration.setURLSchemeHandler(context.coordinator.assetHandler, forURLScheme: "peerspec-asset")

        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.navigationDelegate = context.coordinator
        webView.uiDelegate = context.coordinator
        webView.setValue(false, forKey: "drawsBackground")
        context.coordinator.install(
            webView: webView,
            rendererURL: rendererURL,
            html: html,
            revision: revision,
            requestedOutline: requestedOutline,
            generation: generation
        )
        return webView
    }

    func updateNSView(_ webView: WKWebView, context: Context) {
        context.coordinator.position = $position
        context.coordinator.assetLoader = assetLoader
        context.coordinator.documentLink = documentLink
        context.coordinator.onFailure = onFailure
        context.coordinator.update(
            webView: webView,
            rendererURL: rendererURL,
            html: html,
            revision: revision,
            requestedOutline: requestedOutline,
            generation: generation
        )
    }

    static func dismantleNSView(_ webView: WKWebView, coordinator: Coordinator) {
        coordinator.capturePosition(from: webView)
        coordinator.cancel()
        webView.stopLoading()
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
    }

    /// Owns one reader generation, navigation policy and saved presentation position.
    @MainActor
    final class Coordinator: NSObject, WKNavigationDelegate, WKUIDelegate {
        var position: Binding<CGPoint>
        var assetLoader: @MainActor (String, UInt64) async throws -> AssetData
        var documentLink: @MainActor (String, String?, UInt64) -> Void
        var onFailure: @MainActor (String?) -> Void
        let assetHandler: ReaderAssetSchemeHandler

        private var rendererURL: URL?
        private var revision = ""
        private var html = ""
        private var generation: UInt64 = 0
        private var requestedOutline: OutlineRequest?
        private var didLoadShell = false
        private var didCaptureValidationReader = false
        private var observer: NSObjectProtocol?

        init(
            position: Binding<CGPoint>,
            assetLoader: @escaping @MainActor (String, UInt64) async throws -> AssetData,
            documentLink: @escaping @MainActor (String, String?, UInt64) -> Void,
            onFailure: @escaping @MainActor (String?) -> Void
        ) {
            self.position = position
            self.assetLoader = assetLoader
            self.documentLink = documentLink
            self.onFailure = onFailure
            assetHandler = ReaderAssetSchemeHandler(load: assetLoader)
        }

        func install(
            webView: WKWebView,
            rendererURL: URL,
            html: String,
            revision: String,
            requestedOutline: OutlineRequest?,
            generation: UInt64
        ) {
            self.rendererURL = rendererURL
            self.html = html
            self.revision = revision
            self.requestedOutline = requestedOutline
            self.generation = generation
            assetHandler.update(generation: generation, load: assetLoader)
            webView.loadFileURL(rendererURL, allowingReadAccessTo: rendererURL.deletingLastPathComponent())
        }

        func update(
            webView: WKWebView,
            rendererURL: URL,
            html: String,
            revision: String,
            requestedOutline: OutlineRequest?,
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
                    generation: generation
                )
                return
            }
            if self.revision != revision || self.html != html || self.generation != generation {
                self.revision = revision
                self.html = html
                self.generation = generation
                self.requestedOutline = requestedOutline
                if didLoadShell { render(html: html, in: webView) }
            } else if self.requestedOutline != requestedOutline {
                self.requestedOutline = requestedOutline
                reveal(request: requestedOutline, in: webView)
            }
        }

        func cancel() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            assetHandler.cancelAll()
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            didLoadShell = true
            render(html: html, in: webView)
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

        private func render(html: String, in webView: WKWebView) {
            onFailure(nil)
            let savedPosition = position.wrappedValue
            let requestedGeneration = generation
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView else { return }
                do {
                    _ = try await webView.callAsyncJavaScript(
                        "return window.peerSpecRender(markup)",
                        arguments: ["markup": html],
                        in: nil,
                        contentWorld: .page
                    )
                    guard self.generation == requestedGeneration else { return }
                    _ = try await webView.callAsyncJavaScript(
                        "window.scrollTo(x, y)",
                        arguments: ["x": Double(savedPosition.x), "y": Double(savedPosition.y)],
                        in: nil,
                        contentWorld: .page
                    )
                    self.reveal(request: self.requestedOutline, in: webView)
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

/// Serves only generation-bound captured assets from the Rust inventory to WebKit.
@MainActor
private final class ReaderAssetSchemeHandler: NSObject, WKURLSchemeHandler {
    typealias Loader = @MainActor (String, UInt64) async throws -> AssetData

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
        guard let url = urlSchemeTask.request.url,
              url.scheme == "peerspec-asset",
              url.user == nil,
              url.password == nil,
              url.port == nil,
              url.query == nil,
              let resourceID = url.host(percentEncoded: false),
              !resourceID.isEmpty,
              url.path.isEmpty || url.path == "/" else {
            urlSchemeTask.didFailWithError(URLError(.unsupportedURL))
            return
        }
        let generation = generation
        requests[id] = Task { [weak self] in
            guard let self else { return }
            do {
                let asset = try await load(resourceID, generation)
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
