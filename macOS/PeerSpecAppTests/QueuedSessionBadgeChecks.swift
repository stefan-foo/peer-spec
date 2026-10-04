import AppKit
import Foundation

/// Verifies shared queue updates reach mounted production session rows without opening each chat.
@MainActor
enum QueuedSessionBadgeChecks {
    static func expectPositions(in window: NSWindow, queuedRows: [String: UInt64],
                                unqueuedRows: [String] = [], rowIdentifierPrefix: String = "discussion-",
                                rowTitles: [String: String] = [:]) async throws {
        func attribute(_ object: NSObject, _ name: String) -> AnyObject? {
            let selector = NSSelectorFromString(name)
            guard object.responds(to: selector) else { return nil }
            return object.perform(selector)?.takeUnretainedValue()
        }
        var diagnostics: [String] = []
        func rowLabels() -> [String: String] {
            diagnostics.removeAll(keepingCapacity: true)
            var accessibleLabels: [String] = []
            var visited = Set<ObjectIdentifier>()
            var labels: [String: String] = [:]
            func visit(_ object: NSObject, depth: Int) {
                guard depth < 40, visited.insert(ObjectIdentifier(object)).inserted else { return }
                if let label = (attribute(object, "accessibilityLabel") as? String) ?? (attribute(object, "accessibilityValue") as? String) {
                    accessibleLabels.append(label)
                    diagnostics.append("\(String(describing: type(of: object))): \(attribute(object, "accessibilityIdentifier") as? String ?? "no identifier") — \(label)")
                }
                if let identifier = attribute(object, "accessibilityIdentifier") as? String,
                   identifier.hasPrefix(rowIdentifierPrefix),
                   let label = (attribute(object, "accessibilityLabel") as? String)
                        ?? (attribute(object, "accessibilityValue") as? String) {
                    labels[String(identifier.dropFirst(rowIdentifierPrefix.count))] = label
                }
                for name in ["accessibilityChildren", "accessibilityRows", "accessibilityVisibleChildren"] {
                    for child in attribute(object, name) as? [Any] ?? [] {
                        if let child = child as? NSObject { visit(child, depth: depth + 1) }
                    }
                }
                // SwiftUI's outline does not expose row identifiers at its table boundary.
                // Traverse the mounted row hosting views, retaining the row's combined label.
                if let view = object as? NSView {
                    for child in view.subviews { visit(child, depth: depth + 1) }
                }
            }
            visit(window, depth: 0)
            for (id, title) in rowTitles where labels[id] == nil {
                labels[id] = accessibleLabels.first { $0.hasPrefix("\(title), ") }
            }
            return labels
        }
        let deadline = ContinuousClock.now.advanced(by: .seconds(12))
        while true {
            let mounted = rowLabels()
            let queuedMatches = queuedRows.allSatisfy { id, position in
                mounted[id].map {
                    $0.hasSuffix("Queued, position \(position)") || $0.contains("Queued, position \(position),")
                } == true
            }
            let unqueuedMatches = unqueuedRows.allSatisfy { id in
                mounted[id].map { !$0.contains("Queued, position ") } == true
            }
            if queuedMatches && unqueuedMatches { return }
            guard ContinuousClock.now < deadline else {
                if let content = window.contentView, let bitmap = content.bitmapImageRepForCachingDisplay(in: content.bounds) {
                    content.cacheDisplay(in: content.bounds, to: bitmap)
                    if let png = bitmap.representation(using: .png, properties: [:]) {
                        try png.write(to: URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(".build/queued-session-badge-failure.png"))
                    }
                }
                fatalError("Mounted queue badges did not follow queue order: expected=\(queuedRows), unqueued=\(unqueuedRows), rendered=\(mounted), AX=\(diagnostics)")
            }
            try await Task.sleep(for: .milliseconds(50))
        }
    }
}
