import AppKit
import SwiftUI

/// Main-actor presentation geometry shared by the active reader and its native overview scroller.
/// Only the installed reader may publish or scroll; replacing it invalidates the previous owner's callbacks.
@MainActor
final class ReaderScrollOverview: ObservableObject {
    /// Measured vertical viewport and verified discussion positions, normalized against document height.
    struct Geometry: Equatable {
        let offset: CGFloat
        let viewport: CGFloat
        let height: CGFloat
        let markers: [String: ClosedRange<CGFloat>]
        var proportion: CGFloat { min(1, viewport / height) }
        var value: CGFloat { height > viewport ? offset / (height - viewport) : 0 }
    }

    /// One native scroll intent. Its identity lets measured acknowledgements preserve newer input.
    struct ScrollRequest: Equatable {
        let id: UUID
        let value: CGFloat
    }

    @Published private(set) var geometry: Geometry?
    @Published private(set) var request: ScrollRequest?
    private(set) var currentRequest: ScrollRequest?
    private var currentGeometry: Geometry?
    private var publicationScheduled = false
    private var owner: UUID?
    private var scroll: (@MainActor (ScrollRequest) -> Void)?

    func install(owner: UUID, scroll: @escaping @MainActor (ScrollRequest) -> Void) {
        if self.owner != owner {
            currentGeometry = nil
            currentRequest = nil
            schedulePublication()
        }
        self.owner = owner
        self.scroll = scroll
    }

    /// Invalidates measurements for the current reader's new revision without replacing its ownership.
    func reset(owner: UUID) {
        guard self.owner == owner else { return }
        currentGeometry = nil
        currentRequest = nil
        schedulePublication()
    }

    func remove(owner: UUID) {
        guard self.owner == owner else { return }
        self.owner = nil
        scroll = nil
        currentGeometry = nil
        currentRequest = nil
        schedulePublication()
    }

    /// Invalid or stale renderer measurements cannot update the current native scroll control.
    func update(owner: UUID, offset: CGFloat, viewport: CGFloat, height: CGFloat,
                markers: [String: ClosedRange<CGFloat>], acknowledging requestID: UUID? = nil) {
        guard self.owner == owner, offset.isFinite, viewport.isFinite, height.isFinite,
              offset >= 0, viewport > 0, height > 0,
              markers.values.allSatisfy({ $0.lowerBound.isFinite && $0.upperBound.isFinite
                  && $0.lowerBound >= 0 && $0.upperBound <= 1 }) else { return }
        let next = Geometry(offset: min(offset, max(0, height - viewport)), viewport: viewport,
                            height: height, markers: markers)
        if currentGeometry != next {
            currentGeometry = next
            schedulePublication()
        }
        if let requestID, currentRequest?.id == requestID {
            currentRequest = nil
            schedulePublication()
        }
    }

    /// Coalesces publication after representable creation/update/removal. Publishing synchronously
    /// from AppKit teardown can reenter SwiftUI's graph invalidation and violate exclusivity.
    private func schedulePublication() {
        guard !publicationScheduled else { return }
        publicationScheduled = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.publicationScheduled = false
            if self.geometry != self.currentGeometry { self.geometry = self.currentGeometry }
            if self.request != self.currentRequest { self.request = self.currentRequest }
        }
    }

    /// Scrolls immediately without animation; the reader publishes the resulting measured viewport.
    func scroll(to value: CGFloat) {
        guard value.isFinite, currentGeometry != nil else { return }
        let request = ScrollRequest(id: UUID(), value: min(1, max(0, value)))
        currentRequest = request
        schedulePublication()
        scroll?(request)
    }

    /// Releases only an explicitly refused/failed request; no completion or new measurement is inferred.
    func failScroll(owner: UUID, requestID: UUID) {
        guard self.owner == owner, currentRequest?.id == requestID else { return }
        currentRequest = nil
        schedulePublication()
    }
}

/// Native scroller in a stable reserved track, visible only after a scrollable document is measured.
/// AppKit owns knob tracking, page clicks and accessibility actions.
struct ReaderOverviewScroller: NSViewRepresentable {
    @ObservedObject var overview: ReaderScrollOverview

    func makeCoordinator() -> Coordinator { Coordinator(overview: overview) }
    func makeNSView(context: Context) -> NSScroller {
        let scroller = ReaderNativeScroller(frame: NSRect(x: 0, y: 0, width: 14, height: 200))
        scroller.scrollerStyle = .legacy
        scroller.controlSize = .small
        scroller.target = context.coordinator
        scroller.action = #selector(Coordinator.scroll(_:))
        scroller.scrollWheelAction = { [weak coordinator = context.coordinator] points in
            coordinator?.scroll(by: points)
        }
        scroller.setAccessibilityLabel("Document scroll position")
        scroller.setAccessibilityIdentifier("document-overview-scroller")
        updateNSView(scroller, context: context)
        return scroller
    }
    func updateNSView(_ scroller: NSScroller, context: Context) {
        let geometry = overview.geometry
        // An empty WebKit shell and an unmeasured reader have no meaningful thumb. Keep the
        // surrounding track in place, but never flash a full-height knob during loading.
        scroller.isHidden = geometry == nil || (geometry?.proportion ?? 1) >= 1
        // AppKit owns the thumb during tracking. Older WebKit measurements must not pull it
        // backward, including the interval between mouse-up and the final scroll acknowledgement.
        if (scroller as? ReaderNativeScroller)?.isTracking != true {
            scroller.knobProportion = geometry?.proportion ?? 1
            scroller.doubleValue = Double(overview.currentRequest?.value ?? geometry?.value ?? 0)
        }
        scroller.isEnabled = (overview.geometry?.proportion ?? 1) < 1
    }

    /// Routes native scroll actions to the current reader without taking document focus.
    @MainActor final class Coordinator: NSObject {
        let overview: ReaderScrollOverview
        init(overview: ReaderScrollOverview) { self.overview = overview }

        /// Accumulates precise trackpad/wheel deltas against the latest request, without waiting for WebKit.
        func scroll(by points: CGFloat) {
            guard points.isFinite, let geometry = overview.geometry, geometry.height > geometry.viewport else { return }
            overview.scroll(to: (overview.currentRequest?.value ?? geometry.value)
                - points / (geometry.height - geometry.viewport))
        }

        @objc func scroll(_ sender: NSScroller) {
            guard let geometry = overview.geometry else { return }
            let page = geometry.viewport * 0.9 / max(1, geometry.height - geometry.viewport)
            let value = overview.currentRequest?.value ?? geometry.value
            switch sender.hitPart {
            case .knob:
                overview.scroll(to: CGFloat(sender.doubleValue))
            case .decrementPage: overview.scroll(to: value - page)
            case .incrementPage: overview.scroll(to: value + page)
            case .decrementLine: overview.scroll(to: value - page / 10)
            case .incrementLine: overview.scroll(to: value + page / 10)
            default: overview.scroll(to: CGFloat(sender.doubleValue))
            }
        }
    }
}

/// Keeps asynchronous reader measurements from interrupting AppKit's native mouse tracking loop.
@MainActor
private final class ReaderNativeScroller: NSScroller {
    private(set) var isTracking = false
    var scrollWheelAction: @MainActor (CGFloat) -> Void = { _ in }

    override func scrollWheel(with event: NSEvent) {
        scrollWheelAction(event.scrollingDeltaY * (event.hasPreciseScrollingDeltas ? 1 : 10))
    }

    override func mouseDown(with event: NSEvent) {
        isTracking = true
        defer { isTracking = false }
        super.mouseDown(with: event)
    }
}
