import CoreServices
import Foundation

/// The macOS file-event source: one FSEvents stream over the directories the core asks to be watched.
///
/// This is platform integration only. The core decides what to watch (`Workbench.watchRoots()`), which
/// events concern which project or standalone specification, how to coalesce them and what to refresh
/// (`Workbench.noteFileEvents(paths:)`). The stream therefore forwards every changed path it receives, with no
/// relevance filter and no debounce of its own beyond the short FSEvents delivery latency.
///
/// Ownership and isolation: created and used on the main actor, which is also the dispatch queue the stream
/// delivers on. `replacePaths(_:)` closes the previous stream before it opens the next one, and releasing the
/// object closes the stream.
@MainActor
final class FileEventStream {
    /// FSEvents batches events for this long before delivering them. The core coalesces further.
    private static let deliveryLatency: CFTimeInterval = 0.1

    /// The watched directories, sorted, as most recently applied. Empty while no stream runs.
    private(set) var paths: [String] = []

    private let onEvents: @MainActor ([String]) -> Void
    // The stream address is stored as a Sendable integer so nonisolated deinit can close it safely.
    private var streamAddress: UInt?

    /// `onEvents` receives the absolute paths of each delivered batch, on the main actor.
    init(onEvents: @escaping @MainActor ([String]) -> Void) {
        self.onEvents = onEvents
    }

    deinit {
        if let streamAddress, let stream = OpaquePointer(bitPattern: streamAddress) {
            FSEventStreamStop(stream)
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
        }
    }

    /// Watches exactly `newPaths` (absolute directories). An unchanged set keeps the running stream; an empty
    /// set stops watching. Returns false when the system refused to start a stream for a non-empty set, in
    /// which case nothing is watched.
    @discardableResult
    func replacePaths(_ newPaths: [String]) -> Bool {
        let sorted = Array(Set(newPaths)).sorted()
        guard sorted != paths else { return true }
        closeStream()
        paths = sorted
        guard !sorted.isEmpty else { return true }

        var context = FSEventStreamContext(
            version: 0,
            info: Unmanaged.passUnretained(self).toOpaque(),
            retain: nil,
            release: nil,
            copyDescription: nil
        )
        let callback: FSEventStreamCallback = { _, info, count, rawPaths, _, _ in
            guard let info else { return }
            // The stream is bound to the main dispatch queue below, so this actor assertion is guaranteed.
            MainActor.assumeIsolated {
                let source = Unmanaged<FileEventStream>.fromOpaque(info).takeUnretainedValue()
                // UseCFTypes makes rawPaths a borrowed CFArray for this callback's lifetime.
                if let eventPaths = Unmanaged<CFArray>.fromOpaque(rawPaths).takeUnretainedValue() as? [String],
                   eventPaths.count == count {
                    source.onEvents(eventPaths)
                } else {
                    // The changed paths are unreadable, so every watched directory is reported as changed.
                    source.onEvents(source.paths)
                }
            }
        }
        let flags = FSEventStreamCreateFlags(
            kFSEventStreamCreateFlagWatchRoot
                | kFSEventStreamCreateFlagFileEvents
                | kFSEventStreamCreateFlagUseCFTypes
        )
        guard let stream = FSEventStreamCreate(
            nil,
            callback,
            &context,
            sorted as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow),
            Self.deliveryLatency,
            flags
        ) else {
            paths = []
            return false
        }
        FSEventStreamSetDispatchQueue(stream, .main)
        guard FSEventStreamStart(stream) else {
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
            paths = []
            return false
        }
        streamAddress = UInt(bitPattern: stream)
        return true
    }

    private func closeStream() {
        guard let streamAddress, let stream = OpaquePointer(bitPattern: streamAddress) else { return }
        FSEventStreamStop(stream)
        FSEventStreamInvalidate(stream)
        FSEventStreamRelease(stream)
        self.streamAddress = nil
        paths = []
    }
}
