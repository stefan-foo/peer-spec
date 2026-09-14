import AppKit
import WebKit

/// A renderer-owned diagram rectangle in CSS viewport coordinates.
///
/// The identifier and rectangle are presentation data only. They never identify source ranges or
/// authorize an operation outside the packaged renderer generation that supplied them.
struct ReaderDiagramViewport: Equatable {
    let id: String
    let rect: CGRect
    let scale: CGFloat
}

/// One bounded presentation-only request to change a renderer diagram's local scale.
struct ReaderDiagramZoomRequest {
    let id: String
    let factor: CGFloat
    let anchorX: CGFloat
    let anchorY: CGFloat
    let generation: UInt64
}

/// Keeps normal WebKit magnification smooth while routing a gesture that begins on a diagram to
/// the renderer's diagram-only zoom API. Its state is confined to the current WebKit generation.
@MainActor
final class MagnifyingWebReader: WKWebView {
    typealias DiagramZoom = @MainActor (ReaderDiagramZoomRequest) async -> Bool
    typealias DiagramReset = @MainActor (String, UInt64) async -> Bool

    /// Called once after a document pinch ends, so SwiftUI does not reset WebKit mid-gesture.
    var magnificationChanged: @MainActor (CGFloat) -> Void = { _ in }
    var applyDiagramZoom: DiagramZoom = { _ in false }
    var resetDiagramZoom: DiagramReset = { _, _ in false }

    private weak var readerHost: InlineReaderHost?
    private var generation: UInt64 = 0
    private var diagramRects: [String: CGRect] = [:]
    private var diagramControls: [String: ReaderDiagramMagnificationControls] = [:]
    private var activeDiagramTarget: DiagramTarget?
    private var discardingDiagramGesture = false
    private var isMagnifyingDocument = false
    private var pendingDiagramCommands: [DiagramPresentationCommand] = []
    private var diagramPresentationTask: Task<Void, Never>?

    /// True while WebKit is applying a normal document pinch and must not be reset from SwiftUI.
    var isHandlingDocumentMagnification: Bool { isMagnifyingDocument }

    func attach(to host: InlineReaderHost) {
        readerHost = host
    }

    /// Discards renderer-owned geometry and controls when a document generation changes.
    func resetDiagramPresentation(generation: UInt64) {
        self.generation = generation
        discardingDiagramGesture = discardingDiagramGesture || activeDiagramTarget != nil
        activeDiagramTarget = nil
        pendingDiagramCommands.removeAll()
        diagramPresentationTask?.cancel()
        diagramPresentationTask = nil
        diagramRects.removeAll()
        diagramControls.values.forEach { $0.removeFromSuperview() }
        diagramControls.removeAll()
    }

    /// Updates native diagram controls from one generation-checked renderer geometry report.
    func updateDiagramViewports(
        _ viewports: [ReaderDiagramViewport],
        viewportSize: CGSize,
        generation: UInt64
    ) {
        guard generation == self.generation,
              viewportSize.width.isFinite, viewportSize.width > 0,
              viewportSize.height.isFinite, viewportSize.height > 0 else { return }
        // `innerWidth`/`innerHeight` are live CSS viewport dimensions. Their ratio to the native
        // bounds is the presentation scale after a WebKit document magnification; applying the
        // magnification value again would double-scale controls on implementations that shrink
        // the CSS viewport while zooming.
        let xScale = bounds.width / viewportSize.width
        let yScale = bounds.height / viewportSize.height
        guard xScale.isFinite, xScale > 0, yScale.isFinite, yScale > 0 else { return }

        var nextRects: [String: CGRect] = [:]
        for viewport in viewports {
            let rect = CGRect(
                x: viewport.rect.minX * xScale,
                y: viewport.rect.minY * yScale,
                width: viewport.rect.width * xScale,
                height: viewport.rect.height * yScale
            )
            guard rect.width > 0, rect.height > 0 else { continue }
            nextRects[viewport.id] = rect
            let controls = diagramControls[viewport.id] ?? makeDiagramControls(for: viewport.id)
            let visibleRect = rect.intersection(bounds)
            guard visibleRect.width >= 78, visibleRect.height >= 30 else {
                controls.isHidden = true
                continue
            }
            controls.frame = controlFrame(for: visibleRect)
            controls.isHidden = false
        }
        for id in Set(diagramControls.keys).subtracting(nextRects.keys) {
            diagramControls.removeValue(forKey: id)?.removeFromSuperview()
        }
        diagramRects = nextRects
    }

    override func magnify(with event: NSEvent) {
        switch event.phase {
        case .began:
            beginMagnification(event)
        case .changed:
            continueMagnification(event)
        case .ended, .cancelled:
            finishMagnification(event)
        default:
            // Some pointing devices omit a phase. Preserve WebKit's normal handling rather than
            // letting a current diagram gesture fall through into document magnification.
            if discardingDiagramGesture { return }
            if let target = activeDiagramTarget {
                enqueueDiagramMagnification(event.magnification, target: target)
                return
            }
            super.magnify(with: event)
        }
    }

    private func beginMagnification(_ event: NSEvent) {
        activeDiagramTarget = nil
        discardingDiagramGesture = false
        isMagnifyingDocument = false
        let point = convert(event.locationInWindow, from: nil)
        if let target = diagramTarget(containing: point) {
            activeDiagramTarget = target
            enqueueDiagramMagnification(event.magnification, target: target)
            return
        }
        isMagnifyingDocument = true
        super.magnify(with: event)
    }

    private func continueMagnification(_ event: NSEvent) {
        guard !discardingDiagramGesture else { return }
        if let target = activeDiagramTarget {
            enqueueDiagramMagnification(event.magnification, target: target)
            return
        }
        super.magnify(with: event)
    }

    private func finishMagnification(_ event: NSEvent) {
        if discardingDiagramGesture {
            discardingDiagramGesture = false
            return
        }
        if let target = activeDiagramTarget {
            enqueueDiagramMagnification(event.magnification, target: target)
            activeDiagramTarget = nil
            return
        }
        super.magnify(with: event)
        guard isMagnifyingDocument else { return }
        isMagnifyingDocument = false
        let bounded = min(4, max(0.5, magnification))
        if abs(magnification - bounded) > 0.001 { magnification = bounded }
        magnificationChanged(bounded)
    }

    private func diagramTarget(containing point: CGPoint) -> DiagramTarget? {
        for (id, rect) in diagramRects where rect.contains(point) {
            let x = min(1, max(0, (point.x - rect.minX) / rect.width))
            let y = min(1, max(0, (point.y - rect.minY) / rect.height))
            return DiagramTarget(id: id, anchorX: x, anchorY: y, generation: generation)
        }
        return nil
    }

    private func enqueueDiagramMagnification(_ magnification: CGFloat, target: DiagramTarget) {
        guard magnification.isFinite else { return }
        let factor = min(64, max(1.0 / 64, 1 + magnification))
        guard abs(factor - 1) > 0.000_001 else { return }
        enqueue(.zoom(ReaderDiagramZoomRequest(
                id: target.id,
                factor: factor,
                anchorX: target.anchorX,
                anchorY: target.anchorY,
                generation: target.generation
            )))
    }

    /// Serializes renderer presentation mutations. Adjacent zooms preserve rapid clicks by
    /// multiplying their factors, while a Fit discards only work that has not reached WebKit.
    private func enqueue(_ command: DiagramPresentationCommand) {
        switch command {
        case let .zoom(request):
            if case let .zoom(previous)? = pendingDiagramCommands.last,
               previous.id == request.id,
               previous.generation == request.generation,
               previous.anchorX == request.anchorX,
               previous.anchorY == request.anchorY,
               ((previous.factor > 1 && request.factor > 1)
                   || (previous.factor < 1 && request.factor < 1)) {
                pendingDiagramCommands[pendingDiagramCommands.count - 1] = .zoom(
                    ReaderDiagramZoomRequest(
                        id: previous.id,
                        factor: min(64, max(1.0 / 64, previous.factor * request.factor)),
                        anchorX: previous.anchorX,
                        anchorY: previous.anchorY,
                        generation: previous.generation
                    )
                )
            } else {
                pendingDiagramCommands.append(command)
            }
        case let .fit(id, generation):
            pendingDiagramCommands.removeAll { command in
                command.id == id && command.generation == generation
            }
            pendingDiagramCommands.append(command)
        }
        dispatchDiagramPresentationIfNeeded()
    }

    private func dispatchDiagramPresentationIfNeeded() {
        guard diagramPresentationTask == nil else { return }
        diagramPresentationTask = Task { @MainActor [weak self] in
            await Task.yield()
            guard !Task.isCancelled else { return }
            guard let self, !self.pendingDiagramCommands.isEmpty else {
                self?.diagramPresentationTask = nil
                return
            }
            let command = self.pendingDiagramCommands.removeFirst()
            let accepted: Bool
            let commandGeneration: UInt64
            let commandID: String
            switch command {
            case let .zoom(request):
                accepted = await self.applyDiagramZoom(request)
                commandGeneration = request.generation
                commandID = request.id
            case let .fit(id, generation):
                accepted = await self.resetDiagramZoom(id, generation)
                commandGeneration = generation
                commandID = id
            }
            guard !Task.isCancelled, commandGeneration == self.generation else { return }
            self.diagramPresentationTask = nil
            if !accepted {
                self.pendingDiagramCommands.removeAll { command in
                    command.id == commandID && command.generation == commandGeneration
                }
            }
            self.dispatchDiagramPresentationIfNeeded()
        }
    }

    private func makeDiagramControls(for id: String) -> ReaderDiagramMagnificationControls {
        let controls = ReaderDiagramMagnificationControls(
            zoomIn: { [weak self] in self?.zoomDiagram(id, factor: 1.2) },
            zoomOut: { [weak self] in self?.zoomDiagram(id, factor: 1.0 / 1.2) },
            fit: { [weak self] in self?.fitDiagram(id) }
        )
        diagramControls[id] = controls
        readerHost?.install(controls)
        return controls
    }

    private func controlFrame(for rect: CGRect) -> CGRect {
        let size = CGSize(width: 70, height: 22)
        return CGRect(
            x: max(rect.minX + 4, rect.maxX - size.width - 4),
            y: rect.minY + 4,
            width: size.width,
            height: size.height
        )
    }

    private func zoomDiagram(_ id: String, factor: CGFloat) {
        guard diagramRects[id] != nil else { return }
        enqueue(.zoom(ReaderDiagramZoomRequest(
            id: id,
            factor: factor,
            anchorX: 0.5,
            anchorY: 0.5,
            generation: generation
        )))
    }

    private func fitDiagram(_ id: String) {
        guard diagramRects[id] != nil else { return }
        enqueue(.fit(id: id, generation: generation))
    }

    /// The fixed target selected when a pinch starts, so scroll/reflow cannot retarget it mid-gesture.
    private struct DiagramTarget {
        let id: String
        let anchorX: CGFloat
        let anchorY: CGFloat
        let generation: UInt64
    }

    /// One pending renderer presentation command with no source or conversation authority.
    private enum DiagramPresentationCommand {
        case zoom(ReaderDiagramZoomRequest)
        case fit(id: String, generation: UInt64)

        var id: String {
            switch self {
            case let .zoom(request): request.id
            case let .fit(id, _): id
            }
        }

        var generation: UInt64 {
            switch self {
            case let .zoom(request): request.generation
            case let .fit(_, generation): generation
            }
        }
    }
}

/// Compact app-native controls over a renderer diagram; the renderer never owns these actions.
@MainActor
private final class ReaderDiagramMagnificationControls: NSVisualEffectView {
    private let stack = NSStackView()

    init(zoomIn: @escaping () -> Void, zoomOut: @escaping () -> Void, fit: @escaping () -> Void) {
        super.init(frame: .zero)
        material = .hudWindow
        blendingMode = .withinWindow
        state = .active
        wantsLayer = true
        layer?.cornerRadius = 5
        layer?.masksToBounds = true
        setAccessibilityRole(.group)
        setAccessibilityLabel("Diagram zoom controls")

        stack.orientation = .horizontal
        stack.spacing = 1
        stack.edgeInsets = NSEdgeInsets(top: 1, left: 2, bottom: 1, right: 2)
        let buttons = [
            button(symbol: "minus", label: "Zoom out diagram", action: zoomOut),
            button(symbol: "arrow.counterclockwise", label: "Fit diagram", action: fit),
            button(symbol: "plus", label: "Zoom in diagram", action: zoomIn)
        ]
        for button in buttons {
            stack.addArrangedSubview(button)
        }
        addSubview(stack)
    }

    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        stack.frame = bounds
    }

    private func button(symbol: String, label: String, action: @escaping () -> Void) -> ReaderDiagramActionButton {
        let button = ReaderDiagramActionButton(action: action)
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        button.bezelStyle = .inline
        button.controlSize = .small
        button.imagePosition = .imageOnly
        button.toolTip = label
        button.setAccessibilityLabel(label)
        button.setFrameSize(NSSize(width: 20, height: 20))
        return button
    }
}

/// Bridges one AppKit button target/action to a retained native diagram presentation closure.
@MainActor
private final class ReaderDiagramActionButton: NSButton {
    private let handler: () -> Void

    init(action: @escaping () -> Void) {
        handler = action
        super.init(frame: .zero)
        target = self
        self.action = #selector(performAction)
    }

    required init?(coder: NSCoder) { nil }

    @objc private func performAction() {
        handler()
    }
}
