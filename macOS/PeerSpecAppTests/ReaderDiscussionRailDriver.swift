            // Each relaunch below replaces this model, so no check keeps the previous workbench (and its lock) alive.
            var model = model
import AppKit
import SwiftUI
import WebKit

/// Exercises the real reader, toolbar, verified anchors and shared drafts using disposable local data.
@main
struct ReaderDiscussionRailDriver {
    @MainActor static func main() async throws {
        _ = NSApplication.shared
        let seedIndex = CommandLine.arguments.firstIndex(of: "--seed")
        let root = seedIndex.map { URL(fileURLWithPath: CommandLine.arguments[$0 + 1]) }
            ?? FileManager.default.temporaryDirectory.appendingPathComponent("reader-rail-\(UUID())")
        defer { if seedIndex == nil { try? FileManager.default.removeItem(at: root) } }
        let specURL = root.appendingPathComponent("project/.specs/reader-review")
        try FileManager.default.createDirectory(at: specURL, withIntermediateDirectories: true)
        let source = "# Reader review\n\nCafé 🚀 — preserve the document while discussing its details.\n\n"
            + (1...40).map {
                "## Section \($0)\n\nPassage \($0) explains the review workflow and its source ownership. "
                    + String(repeating: "Keep the current passage visible as the chat sidebar changes the available reading width. ", count: 6)
                    + "\n\n"
            }.joined()
        try Data(source.utf8).write(to: specURL.appendingPathComponent("README.md"))
        let state = root.appendingPathComponent("state")
        // One workbench may hold a data directory, so seed it in a scope that ends before the model opens it.
        let spec = try await { () async throws -> SpecificationRow in
            let seeding = try await Workbench(dataDirectory: state.path, interface: "ReaderDiscussionRailDriver setup")
            _ = try await seeding.addProject(operationId: UUID().uuidString, path: root.appendingPathComponent("project").path, label: "Reader review")
            return try await seeding.openSpecification(path: specURL.path)
        }()
        let model = WorkbenchViewModel(arguments: ["reader-rail-check", "--data-directory", state.path])
        await model.start()
        model.select(.specification(spec.id))
        try await wait { model.documentSnapshot != nil && model.conversations != nil }
        if CommandLine.arguments.contains("--empty-list-only") {
            try await checkEmptyList(model)
            print("EMPTY_LIST_TOP_ALIGNMENT=PASS")
            return
        }
        if CommandLine.arguments.contains("--pin-persistence-only")
            || CommandLine.arguments.contains("--disclosure-persistence-only") {
            NSApp.setActivationPolicy(.regular)
            NSApp.accessibilitySetValue(true, forAttribute: NSAccessibility.Attribute(rawValue: "AXEnhancedUserInterface"))
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
                styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
            window.toolbarStyle = .unified
            window.titleVisibility = .hidden
            window.isReleasedWhenClosed = false
            defer { window.close() }
            let hosting = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
            hosting.sizingOptions = [.minSize]
            window.contentViewController = hosting
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            require(!model.isInlineChatRailExpanded, "new workbenches start with the list collapsed")
            try await wait { accessibilityElement(window, identifier: "toggle-inline-chat-rail") != nil }
            guard let disclosure = accessibilityElement(window, identifier: "toggle-inline-chat-rail") else {
                fatalError("missing disclosure")
            }
            _ = disclosure.perform(NSSelectorFromString("accessibilityPerformPress"))
            try await wait { model.isInlineChatRailExpanded && !model.isSavingPreferences }
            require(try await model.workbench?.presentationPreferences().inlineChatRailExpanded == true,
                    "explicit disclosure persists through the core")
            try await wait { accessibilityElement(window, identifier: "dock-inline-chat-rail") != nil }
            guard let pin = accessibilityElement(window, identifier: "dock-inline-chat-rail") else { fatalError("missing pin") }
            _ = pin.perform(NSSelectorFromString("accessibilityPerformPress"))
            try await wait { model.isInlineChatRailDocked && !model.isSavingPreferences }
            require(try await model.workbench?.presentationPreferences().inlineChatRailDocked == true, "pin persists through core settings")
            model.savePreferences(appearance: .dark)
            try await wait { !model.isSavingPreferences && model.appearancePreference == .dark }
            model = try await relaunch(model, name: "reader-rail-reopen", state: state, specificationID: spec.id) {
                hosting.rootView = WorkbenchView(model: $0).frame(minWidth: 900, minHeight: 600)
            }
            require(model.isInlineChatRailDocked && model.isInlineChatRailExpanded
                    && model.appearancePreference == .dark,
                    "pin and disclosure survive another preference save and a new app model")
            try await wait { accessibilityElement(window, identifier: "dock-inline-chat-rail") != nil }
            guard let dockedPin = accessibilityElement(window, identifier: "dock-inline-chat-rail") else { fatalError("missing docked pin") }
            _ = dockedPin.perform(NSSelectorFromString("accessibilityPerformPress"))
            try await wait { !model.isInlineChatRailDocked && !model.isSavingPreferences }
            model = try await relaunch(model, name: "reader-rail-floating", state: state, specificationID: spec.id) {
                hosting.rootView = WorkbenchView(model: $0).frame(minWidth: 900, minHeight: 600)
            }
            require(!model.isInlineChatRailDocked, "unpin survives a new app model")
            try await wait { accessibilityElement(window, identifier: "toggle-inline-chat-rail") != nil }
            guard let expandedDisclosure = accessibilityElement(window, identifier: "toggle-inline-chat-rail") else {
                fatalError("missing expanded disclosure")
            }
            _ = expandedDisclosure.perform(NSSelectorFromString("accessibilityPerformPress"))
            try await wait { !model.isInlineChatRailExpanded && !model.isSavingPreferences }
            model = try await relaunch(model, name: "reader-rail-collapsed", state: state, specificationID: spec.id) {
                hosting.rootView = WorkbenchView(model: $0).frame(minWidth: 900, minHeight: 600)
            }
            require(!model.isInlineChatRailExpanded, "explicit collapse survives a new app model")
            // A selected chat may disclose the list temporarily; unrelated saves retain the user's choice.
            model.isInlineChatRailExpanded = true
            model.savePreferences(appearance: .light)
            try await wait { !model.isSavingPreferences && model.appearancePreference == .light }
            require(model.isInlineChatRailExpanded, "appearance saving preserves current presentation")
            model = try await relaunch(model, name: "reader-rail-temporary", state: state, specificationID: spec.id) {
                hosting.rootView = WorkbenchView(model: $0).frame(minWidth: 900, minHeight: 600)
            }
            require(!model.isInlineChatRailExpanded, "temporary disclosure does not overwrite explicit collapse")
            // The relaunched model shows the list temporarily again, as a selected chat would.
            model.isInlineChatRailExpanded = true

            let settings = state.appendingPathComponent("presentation.json")
            let savedSettings = try Data(contentsOf: settings)
            try FileManager.default.removeItem(at: settings)
            try FileManager.default.createDirectory(at: settings, withIntermediateDirectories: false)
            model.savePreferences(inlineChatRailExpanded: false)
            try await wait { !model.isSavingPreferences }
            require(model.isInlineChatRailExpanded && model.alert?.title == "Unable to save preferences",
                    "failed persistence retains the current disclosure and reports the error")
            try FileManager.default.removeItem(at: settings)
            try savedSettings.write(to: settings)
            model.alert = nil
            model.savePreferences(inlineChatRailExpanded: false)
            try await wait { !model.isInlineChatRailExpanded && !model.isSavingPreferences }
            print("INLINE_CHAT_PIN_PERSISTENCE=PASS INLINE_CHAT_DISCLOSURE_PERSISTENCE=PASS DISCLOSURE_SAVE_FAILURE=PASS")
            return
        }
        // Bound only after the relaunch checks above, which must not keep a workspace (and so the workbench) alive.
        guard let snapshot = model.documentSnapshot, let workspace = model.conversations, let core = model.workbench else {
            fatalError("no reader")
        }
        var ids: [String] = []
        guard let longStart = source.range(of: "Passage 30") else { fatalError("missing long passage fixture") }
        let longPassage = String(source[longStart.lowerBound...])
        for (index, passage) in ["Café 🚀", "Passage 1", "Passage 1", "Passage 20", longPassage].enumerated() {
            let range = (source as NSString).range(of: passage)
            guard let id = await workspace.newDiscussion(snapshot: snapshot, range: range),
                  let session = workspace.sessions[id] else { fatalError("no verified discussion") }
            session.title = "Review \(index + 1)"
            session.body = "How should we clarify **\(passage)**?\n\nKeep the document and this thread available while reviewing."
            session.postComment()
            try await wait { !session.isPosting && session.conversation != nil }
            guard session.failure == nil else { fatalError("posting failed") }
            ids.append(id)
        }
        let sessions = ids.compactMap { workspace.sessions[$0] }
        let locations = ReaderDiscussionLocation.locations(snapshot: snapshot, sessions: sessions)
        require(locations.count == 5 && locations.first?.line == 3, "Unicode source line mapping")
        require(locations.filter { $0.line == 7 }.count == 2, "multiple discussions on one line")
        require(locations.last?.line == 123 && (locations.last?.lastLine ?? 0) >= 163, "multi-section source range")
        require(ReaderDiscussionLocation.locations(snapshot: snapshot, sessions: []).isEmpty, "empty overview")
        let globalID = await workspace.newGlobalDiscussion(specificationID: spec.id)
        if let globalID, let global = workspace.sessions[globalID] {
            require(ReaderDiscussionLocation.locations(snapshot: snapshot, sessions: [global]).isEmpty, "exclude global threads")
        }
        if seedIndex != nil { print("RAIL_FIXTURE=\(root.path)"); return }
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        // Match the production window minimum; let the window own its size instead of ideal content.
        let hosting = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        hosting.sizingOptions = [.minSize]
        window.contentViewController = hosting
        window.setContentSize(NSSize(width: 1280, height: 820))
        NSApp.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        try await wait { findWebView(window.contentView) != nil }
        guard let web = findWebView(window.contentView) else { fatalError("missing document") }
        try await Task.sleep(for: .milliseconds(800))
        try await wait { model.readerScrollOverview.geometry?.markers.count == 5 }
        let overview = model.readerScrollOverview
        guard let geometry = overview.geometry else { fatalError("missing scroll geometry") }
        if CommandLine.arguments.contains("--status-filter-only") {
            guard let first = workspace.sessions[ids[0]] else { fatalError("missing posted chat") }
            let readerWidth = web.frame.width
            first.body = "Retain this unsent reply"
            model.isInlineChatRailExpanded = true
            model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
            try await Task.sleep(for: .milliseconds(300))
            let beforeToggle = overview.geometry?.offset
            model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot, toggleIfOpen: true)
            try await Task.sleep(for: .milliseconds(300))
            require(model.focusedDiscussionID == nil && model.inlineChatRailDiscussionID == nil
                && model.isInlineChatRailExpanded && first.body == "Retain this unsent reply"
                && overview.geometry?.offset == beforeToggle,
                "clicking the active rail conversation closes only its presentation without scrolling or losing the draft")
            model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot, toggleIfOpen: true)
            try await wait { model.focusedDiscussionID == ids[0] }
            model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot, reveal: true, toggleIfOpen: true)
            require(model.focusedDiscussionID == ids[0] && model.discussionRevealID != nil,
                "explicit reveal keeps an already open conversation visible")
            try await Task.sleep(for: .milliseconds(300))
            first.toggleResolution()
            try await wait { first.conversation?.resolved == true && !first.isResolving }
            let currentLocations = ReaderDiscussionLocation.locations(snapshot: snapshot, sessions: sessions)
            require(currentLocations.filter { InlineChatStatusFilter.resolved.matches($0.session.conversation) }.map(\.id) == [ids[0]],
                "resolved filter includes only resolved attached chats")
            require(Set(currentLocations.filter { InlineChatStatusFilter.unresolved.matches($0.session.conversation) }.map(\.id))
                == Set(ids.dropFirst()), "unresolved filter excludes resolved chats")
            require(currentLocations.filter { InlineChatStatusFilter.all.matches($0.session.conversation) }.count == 5,
                "all filter retains both statuses")
            if let globalID, let unposted = workspace.sessions[globalID] {
                require(unposted.conversation == nil && InlineChatStatusFilter.unresolved.matches(unposted.conversation)
                        && !InlineChatStatusFilter.resolved.matches(unposted.conversation),
                        "unposted drafts belong only to unresolved and all status views")
            }
            let beforeFilter = overview.geometry?.offset
            for filter in [InlineChatStatusFilter.resolved, .unresolved, .all] {
                model.inlineChatStatusFilter = filter
                try await Task.sleep(for: .milliseconds(250))
                require(model.focusedDiscussionID == ids[0] && first.body == "Retain this unsent reply"
                        && overview.geometry?.offset == beforeFilter && findWebView(window.contentView) === web,
                        "status filtering retains the open conversation, draft, reader and reading position")
            }
            first.toggleResolution()
            try await wait { first.conversation?.resolved == false && !first.isResolving }
            require(InlineChatStatusFilter.unresolved.matches(first.conversation)
                && !InlineChatStatusFilter.resolved.matches(first.conversation),
                "reopening immediately changes status-filter membership")
            require(abs(web.frame.width - readerWidth) < 1, "filtering preserves document width")
            print("STATUS_FILTERS=PASS REPEATED_ROW_DISMISSAL=PASS RETAINED_DRAFT=PASS FILTER_READING_POSITION=PASS")
            return
        }
        require(geometry.proportion > 0 && geometry.proportion < 1, "thumb measures visible document range")
        guard let short = geometry.markers[ids[0]], let long = geometry.markers[ids[4]] else {
            fatalError("missing passage extents")
        }
        require(long.upperBound - long.lowerBound > (short.upperBound - short.lowerBound) * 10,
                "overview spans the commented passage proportionally")
        if !CommandLine.arguments.contains("--resize-only") {
            overview.scroll(to: 0.5)
            try await wait { abs((overview.geometry?.value ?? 0) - 0.5) < 0.01 }
            overview.scroll(to: 1)
            try await wait { (overview.geometry?.value ?? 0) > 0.99 }
            overview.scroll(to: 0)
            try await wait { (overview.geometry?.value ?? 1) < 0.01 }
            let unified = try await web.callAsyncJavaScript(
                "return getComputedStyle(document.documentElement).scrollbarWidth === 'none' || getComputedStyle(document.documentElement, '::-webkit-scrollbar').width === '0px'",
                arguments: [:], in: nil, contentWorld: .page)
            require(unified as? Bool == true, "rendered reader suppresses its duplicate vertical scrollbar")
            let staleScroll = try await web.callAsyncJavaScript(
                "return window.peerSpecScrollOverview(0.8, 'stale')", arguments: [:], in: nil, contentWorld: .page)
            require(staleScroll as? Bool == false, "scroll commands require the current renderer generation")
            let smoothScroll = try await web.callAsyncJavaScript("""
                await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                const node = document.querySelector('[data-ps-source]');
                const originalRect = Element.prototype.getBoundingClientRect;
                let passageMeasurements = 0;
                Element.prototype.getBoundingClientRect = function (...args) {
                  if (this.matches('[data-ps-source]')) passageMeasurements++;
                  return originalRect.apply(this, args);
                };
                try {
                  const positions = [];
                  for (let i = 1; i <= 20; i++) {
                    peerSpecScrollOverview(i / 25, '\(model.documentGeneration)');
                    // Duplicate native/window/visual-viewport events must share a frame.
                    for (let n = 0; n < 8; n++) dispatchEvent(new Event('scroll'));
                    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
                    positions.push(scrollY);
                  }
                  return passageMeasurements === 0 && node === document.querySelector('[data-ps-source]')
                    && positions.every((y, i) => i === 0 || y > positions[i - 1]);
                } finally { Element.prototype.getBoundingClientRect = originalRect; }
                """, arguments: [:], in: nil, contentWorld: .page)
            require(smoothScroll as? Bool == true, "continuous scroll reuses passage measurements and never rebuilds or reverses the document")
            try await wait { abs((overview.geometry?.value ?? 0) - 0.8) < 0.01 }
            guard let scroller = findOverviewScroller(window.contentView),
                  let scrollerCoordinator = scroller.target as? ReaderOverviewScroller.Coordinator else {
                fatalError("missing native scroll tracking")
            }
            let wheelStep = (geometry.height - geometry.viewport) * 0.05
            scrollerCoordinator.scroll(by: -wheelStep)
            scrollerCoordinator.scroll(by: -wheelStep)
            try await wait { overview.currentRequest == nil && abs((overview.geometry?.value ?? 0) - 0.9) < 0.01 }
            require(abs(scroller.doubleValue - 0.9) < 0.01, "native wheel bursts accumulate and their measured acknowledgement updates the thumb")
            overview.scroll(to: 0)
            try await wait { (overview.geometry?.value ?? 1) < 0.01 }
        }
        let readerWidth = web.frame.width
        model.isInlineChatRailExpanded = true
        try await Task.sleep(for: .milliseconds(250))
        require(abs(web.frame.width - readerWidth) < 1, "expanding list preserves document width")
        let heightBeforeOpening = overview.geometry?.height
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
        try await wait { model.focusedDiscussionID == ids[0] }
        try await Task.sleep(for: .milliseconds(500))
        require(abs(web.frame.width - readerWidth) < 1, "opening card preserves document width")
        require(overview.geometry?.height == heightBeforeOpening, "floating chats do not add document scroll space or move overview marks")
        guard let widthGrip = findResizeGrip(window.contentView, axis: .width),
              let heightGrip = findResizeGrip(window.contentView, axis: .height) else {
            fatalError("missing native discussion resize grips")
        }
        let initialGripX = widthGrip.convert(.zero, to: nil).x
        let resizePosition = overview.geometry?.offset
        require(widthGrip.accessibilityPerformIncrement(), "accessible width resize")
        try await Task.sleep(for: .milliseconds(150))
        require(abs(widthGrip.convert(.zero, to: nil).x - (initialGripX - 20)) < 1,
                "width grip grows the right-anchored card to the left")
        let initialBottomY = heightGrip.convert(.zero, to: nil).y
        let transcriptHeightBeforeResize = findTranscript(window.contentView)?.frame.height
        require(heightGrip.accessibilityPerformIncrement(), "accessible height resize")
        try await Task.sleep(for: .milliseconds(150))
        require(abs(heightGrip.convert(.zero, to: nil).y - (initialBottomY - 20)) < 1,
                "height grip grows the transcript downward")
        require(abs((findTranscript(window.contentView)?.frame.height ?? 0) - (transcriptHeightBeforeResize ?? 0) - 20) < 1,
                "height resizing allocates the additional space to the native transcript")
        require(abs(web.frame.width - readerWidth) < 1 && overview.geometry?.offset == resizePosition,
                "card resizing preserves document width and reading position")
        let preferredSize = model.inlineChatRailSize
        let retainedSession = workspace.sessions[ids[0]]
        retainedSession?.body = "Retain resize draft"
        model.openInlineChatRailDiscussion(ids[1], snapshot: snapshot)
        try await Task.sleep(for: .milliseconds(200))
        require(model.inlineChatRailSize == preferredSize && retainedSession?.body == "Retain resize draft",
                "switching discussions retains the preferred size and draft")
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
        try await Task.sleep(for: .milliseconds(200))
        guard let cornerGrip = findResizeGrip(window.contentView, axis: .both) else { fatalError("missing corner grip") }
        cornerGrip.resize(CGSize(width: 10000, height: 10000))
        try await Task.sleep(for: .milliseconds(150))
        let cardLeft = findResizeGrip(window.contentView, axis: .width)?.convert(.zero, to: nil).x ?? -1
        let cardBottom = findResizeGrip(window.contentView, axis: .height)?.convert(.zero, to: nil).y ?? -1
        let webBounds = web.convert(web.bounds, to: nil)
        require(cardLeft >= webBounds.minX && cardBottom >= webBounds.minY,
                "oversized card remains within the reader")
        cornerGrip.resize(CGSize(width: -10000, height: -10000))
        try await Task.sleep(for: .milliseconds(150))
        require(model.inlineChatRailSize?.width == 420 && model.inlineChatRailSize?.height == 320,
                "resizing protects usable minimum dimensions")
        model.inlineChatRailSize = preferredSize
        try await Task.sleep(for: .milliseconds(150))
        if CommandLine.arguments.contains("--resize-only") {
            model.isInlineChatRailDocked = true
            window.setContentSize(NSSize(width: 900, height: 600))
            try await Task.sleep(for: .milliseconds(500))
            guard let compactWidth = findResizeGrip(window.contentView, axis: .width),
                  let compactBottom = findResizeGrip(window.contentView, axis: .height) else {
                fatalError("missing compact discussion grips")
            }
            let compactReader = web.convert(web.bounds, to: nil)
            require(compactWidth.convert(.zero, to: nil).x >= compactReader.minX
                    && compactBottom.convert(.zero, to: nil).y >= compactReader.minY
                    && compactBottom.bounds.width + 32 <= web.bounds.width,
                    "compact docked card fits beside the sidebar")
            require(model.inlineChatRailSize == preferredSize && retainedSession?.body == "Retain resize draft",
                    "window constraints preserve the preferred size and draft")
            print("RAIL_RESIZE=PASS TRANSCRIPT_HEIGHT=PASS SIZE_RETENTION=PASS READER_POSITION=PASS SIZE_BOUNDS=PASS COMPACT_DOCKED_CARD=PASS")
            return
        }
        let beforeOpen = overview.geometry?.offset
        model.openInlineChatRailDiscussion(ids[3], snapshot: snapshot)
        try await Task.sleep(for: .milliseconds(350))
        require(model.focusedDiscussionID == ids[3] && model.discussionRevealID == nil
                && overview.geometry?.offset == beforeOpen, "single opening a distant chat preserves the reading position")
        model.openInlineChatRailDiscussion(ids[3], snapshot: snapshot, reveal: true)
        try await wait { (overview.geometry?.value ?? 0) > 0.3 }
        let revealedPosition = overview.geometry?.offset
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
        try await Task.sleep(for: .milliseconds(350))
        require(overview.geometry?.offset == revealedPosition && model.discussionRevealID == nil,
                "opening another chat cannot replay the previous reveal request")
        require(window.toolbar != nil, "production toolbar present")
        guard let first = workspace.sessions[ids[0]], let firstConversationID = first.conversation?.id else {
            fatalError("missing posted session")
        }
        first.body = "Retain this unsent reply"
        model.openInlineChatRailDiscussion(ids[1], snapshot: snapshot)
        try await wait { model.focusedDiscussionID == ids[1] }
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
        try await wait { model.focusedDiscussionID == ids[0] }
        require(first.body == "Retain this unsent reply", "switching retains shared draft")
        try await Task.sleep(for: .milliseconds(300))
        _ = try await web.callAsyncJavaScript(
            "window.resolutionSourceNode = document.querySelector('[data-ps-source]'); return true",
            arguments: [:], in: nil, contentWorld: .page)
        require(NSImage(systemSymbolName: "pin", accessibilityDescription: nil) != nil
                && NSImage(systemSymbolName: "pin.fill", accessibilityDescription: nil) != nil,
                "native docking symbols are available")
        _ = try await web.callAsyncJavaScript("""
            const heading = Array.from(document.querySelectorAll('h2')).find(node => node.textContent === 'Section 20');
            window.dockingPassage = heading.nextElementSibling;
            const text = document.createTreeWalker(dockingPassage, NodeFilter.SHOW_TEXT).nextNode();
            window.dockingRange = document.createRange();
            dockingRange.setStart(text, 0);
            dockingRange.setEnd(text, 1);
            window.scrollTo(0, scrollY + dockingRange.getBoundingClientRect().top - 12);
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
            window.dockingTop = dockingRange.getBoundingClientRect().top;
            window.dockingHeight = dockingPassage.getBoundingClientRect().height;
            const selection = getSelection();
            selection.removeAllRanges();
            selection.addRange(dockingRange.cloneRange());
            window.dockingWidths = new Set([innerWidth]);
            window.recordDockingWidths = true;
            function sample() {
              dockingWidths.add(innerWidth);
              if (recordDockingWidths) requestAnimationFrame(sample);
            }
            requestAnimationFrame(sample);
            return true;
            """, arguments: [:], in: nil, contentWorld: .page)
        model.isInlineChatRailDocked = true
        try await Task.sleep(for: .milliseconds(350))
        require(abs(web.frame.width - (readerWidth - ReaderDiscussionRail.dockedWidth)) < 1,
                "docking reserves a separate column outside document content: \(readerWidth) → \(web.frame.width)")
        require(findWebView(window.contentView) === web && model.focusedDiscussionID == ids[0]
                && first.body == "Retain this unsent reply" && model.discussionRevealID == nil,
                "docking retains the mounted reader, open chat and draft without a reveal")
        let seamlessDocking = try await web.callAsyncJavaScript("""
            window.recordDockingWidths = false;
            return { widths: Array.from(dockingWidths), height: dockingPassage.getBoundingClientRect().height,
              oldHeight: dockingHeight, top: dockingRange.getBoundingClientRect().top, oldTop: dockingTop,
              selection: getSelection().toString(), overflow: document.documentElement.scrollWidth - innerWidth };
            """, arguments: [:], in: nil, contentWorld: .page)
        guard let docking = seamlessDocking as? [String: Any], let widths = docking["widths"] as? [Double],
              let height = docking["height"] as? Double, let oldHeight = docking["oldHeight"] as? Double,
              let top = docking["top"] as? Double, let oldTop = docking["oldTop"] as? Double,
              let overflow = docking["overflow"] as? Double else { fatalError("missing docking measurements") }
        require(widths.count == 2 && height > oldHeight && abs(top - oldTop) < 2
                && docking["selection"] as? String == "P" && overflow <= 0,
                "docking reflows once at the final width, retaining passage and selection without overflow: \(docking)")
        model.isOutlineVisible = true
        try await Task.sleep(for: .milliseconds(350))
        require(web.frame.width >= 360 && findWebView(window.contentView) === web,
                "the outline leaves useful document width alongside a docked list: \(web.frame.width)")
        model.isOutlineVisible = false
        try await Task.sleep(for: .milliseconds(350))
        model.isInlineChatRailExpanded = false
        try await Task.sleep(for: .milliseconds(350))
        require(abs(web.frame.width - readerWidth) < 1 && model.isInlineChatRailDocked,
                "collapsing releases space and remembers docking")
        model.isInlineChatRailExpanded = true
        try await Task.sleep(for: .milliseconds(350))
        require(abs(web.frame.width - (readerWidth - ReaderDiscussionRail.dockedWidth)) < 1,
                "reopening restores the docked column")
        model.isInlineChatRailDocked = false
        try await Task.sleep(for: .milliseconds(350))
        require(abs(web.frame.width - readerWidth) < 1 && findWebView(window.contentView) === web,
                "floating restores the reader width without remounting it")
        let sourceAfterDocking = try await web.callAsyncJavaScript(
            "return window.resolutionSourceNode === document.querySelector('[data-ps-source]')",
            arguments: [:], in: nil, contentWorld: .page)
        require(sourceAfterDocking as? Bool == true, "docking never rebuilds source nodes")
        let retainedPassage = try await web.callAsyncJavaScript(
            "return Math.abs(dockingRange.getBoundingClientRect().top - dockingTop) < 2",
            arguments: [:], in: nil, contentWorld: .page)
        require(retainedPassage as? Bool == true,
                "outline changes, collapse, reopening and undocking retain the same visible text")
        let beforeResolution = overview.geometry?.offset
        first.toggleResolution()
        try await wait { first.conversation?.resolved == true && !first.isResolving }
        try await Task.sleep(for: .milliseconds(300))
        require(workspace.sessions[ids[0]] === first
            && workspace.discussionSummaries[firstConversationID]?.resolved == true,
                "the retained workspace publishes resolution without replacing the session")
        require(model.focusedDiscussionID == ids[0] && first.body == "Retain this unsent reply",
                "resolving preserves the open conversation and its shared draft")
        require(abs(web.frame.width - readerWidth) < 1 && overview.geometry?.offset == beforeResolution,
                "resolution updates the overview without reflow or a scroll jump")
        let retainedSource = try await web.callAsyncJavaScript(
            "return window.resolutionSourceNode === document.querySelector('[data-ps-source]')",
            arguments: [:], in: nil, contentWorld: .page)
        require(retainedSource as? Bool == true, "resolution does not replace rendered source nodes")
        first.toggleResolution()
        try await wait { first.conversation?.resolved == false && !first.isResolving }
        require(workspace.discussionSummaries[firstConversationID]?.resolved == false,
                "reopening publishes current resolution to the overview")
        window.setContentSize(NSSize(width: 900, height: 600))
        try await Task.sleep(for: .milliseconds(300))
        require(model.focusedDiscussionID == ids[0], "resize retains discussion")
        model.setReaderMode(.source)
        model.openInlineChatRailDiscussion(ids[1], snapshot: snapshot)
        require(model.focusedDiscussionID == ids[1] && model.inlineChatRailDiscussionID == ids[1],
                "source presentation reuses the rail session")
        try await wait { findSourceTextView(window.contentView) != nil }
        guard let sourceView = findSourceTextView(window.contentView), let sourceScroll = sourceView.enclosingScrollView else {
            fatalError("missing source view")
        }
        require(sourceView.bounds.width > 100 && sourceView.bounds.height > 0, "source text remains visible")
        require(sourceView.textLayoutManager == nil && sourceView.layoutManager != nil, "source layout engine is stable")
        require(!sourceScroll.hasVerticalScroller, "source uses only the unified vertical track")
        let sourceWidth = sourceScroll.frame.width
        model.isInlineChatRailDocked = true
        try await Task.sleep(for: .milliseconds(350))
        require(abs(sourceScroll.frame.width - (sourceWidth - ReaderDiscussionRail.dockedWidth)) < 1
                && sourceScroll.frame.width >= 300 && findSourceTextView(window.contentView) === sourceView,
                "compact source docking reserves space while retaining the native text view and readable minimum: \(sourceWidth) → \(sourceScroll.frame.width)")
        require(sourceScroll.convert(sourceScroll.bounds, to: window.contentView).maxX
                <= (window.contentView?.bounds.width ?? 0) - ReaderDiscussionRail.dockedWidth + 1,
                "compact document content ends before the docked sidebar begins")
        require(model.focusedDiscussionID == ids[1], "compact docking keeps the selected conversation")
        model.isInlineChatRailDocked = false
        try await Task.sleep(for: .milliseconds(350))
        require(abs(sourceScroll.frame.width - sourceWidth) < 1, "source floating restores document space")
        try await wait(diagnostic: {
            "geometry=\(String(describing: overview.geometry)); source=\(sourceView.frame); "
                + "locations=\(ReaderDiscussionLocation.locations(snapshot: snapshot, sessions: sessions).map(\.id))"
        }) { overview.geometry?.markers.count == 5 }
        overview.scroll(to: 0.75)
        try await wait { abs((overview.geometry?.value ?? 0) - 0.75) < 0.01 }
        let sourceBeforeOpen = overview.geometry?.offset
        let sourceBeforeReveal = model.sourceReveal?.id
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot)
        try await Task.sleep(for: .milliseconds(300))
        require(model.sourceReveal?.id == sourceBeforeReveal && overview.geometry?.offset == sourceBeforeOpen,
                "single opening a source chat preserves its viewport")
        model.openInlineChatRailDiscussion(ids[0], snapshot: snapshot, reveal: true)
        try await wait { (overview.geometry?.value ?? 1) < 0.1 }
        require(model.sourceReveal?.id != sourceBeforeReveal, "explicit source navigation creates a fresh verified reveal")
        require(first.body == "Retain this unsent reply", "scrolling preserves shared draft")
        model.isInlineChatRailDocked = true
        for _ in 0..<2 {
            model.setReaderMode(.read)
            try await wait { findSourceTextView(window.contentView) == nil }
            try await wait { overview.geometry?.markers.count == 5 }
            overview.scroll(to: 0.25)
            try await wait { abs((overview.geometry?.value ?? 0) - 0.25) < 0.01 }
            model.setReaderMode(.source)
            try await wait { findSourceTextView(window.contentView) != nil }
            try await wait { overview.geometry?.markers.count == 5 }
            overview.scroll(to: 0.5)
            try await wait { abs((overview.geometry?.value ?? 0) - 0.5) < 0.01 }
        }
        require(first.body == "Retain this unsent reply" && model.isInlineChatRailDocked,
                "repeated mode switches retain the shared draft and docking choice")
        model.isInlineChatRailDocked = false
        model.dismissFocusedDiscussion()
        try await Task.sleep(for: .milliseconds(250))
        // Stale source evidence must disappear from the overview, without deleting the shared discussion.
        try Data(("# Changed\n\n" + source).utf8).write(to: specURL.appendingPathComponent("README.md"))
        let changed = try await core.readDocument(operationId: UUID().uuidString, specificationId: spec.id, relativePath: "README.md")
        require(ReaderDiscussionLocation.locations(snapshot: changed, sessions: sessions).isEmpty,
                "exclude anchors until their revision is verified again")
        model.openInlineChatRailDiscussion(ids[0], snapshot: changed)
        require(model.focusedDiscussionID == nil, "stale reader snapshot cannot open a rail editor")
        let isolated = ReaderScrollOverview()
        let loadingTrack = NSHostingView(rootView: ReaderOverviewScroller(overview: isolated).frame(width: 14, height: 200))
        loadingTrack.frame = NSRect(x: 0, y: 0, width: 14, height: 200)
        window.contentView?.addSubview(loadingTrack)
        defer { loadingTrack.removeFromSuperview() }
        try await wait { findOverviewScroller(loadingTrack) != nil }
        guard let loadingScroller = findOverviewScroller(loadingTrack) else { fatalError("missing loading scroller") }
        require(loadingScroller.isHidden, "unmeasured loading state never shows a full-height thumb")
        let owner = UUID()
        isolated.install(owner: owner) { _ in }
        isolated.update(owner: owner, offset: 0, viewport: 600, height: 100, markers: [:])
        try await wait { isolated.geometry?.height == 100 }
        try await wait { loadingScroller.isHidden }
        require(isolated.geometry?.proportion == 1 && isolated.geometry?.value == 0, "short document has no scroll range")
        isolated.update(owner: UUID(), offset: 50, viewport: 600, height: 900, markers: [:])
        require(isolated.geometry?.height == 100, "stale scroll owner rejected")
        isolated.update(owner: owner, offset: .nan, viewport: 600, height: 900, markers: [:])
        require(isolated.geometry?.height == 100, "invalid renderer geometry rejected")
        let replacement = UUID()
        isolated.install(owner: replacement) { _ in }
        isolated.update(owner: replacement, offset: 30, viewport: 600, height: 900, markers: [:])
        isolated.reset(owner: owner)
        isolated.remove(owner: owner)
        try await wait { isolated.geometry?.height == 900 }
        try await wait { !loadingScroller.isHidden }
        require(abs(loadingScroller.knobProportion - 600.0 / 900.0) < 0.001,
                "first visible thumb uses measured document geometry")
        require(isolated.geometry?.offset == 30, "outgoing reader cannot reset or remove its replacement")
        var wheelValues: [CGFloat] = []
        var wheelRequests: [ReaderScrollOverview.ScrollRequest] = []
        isolated.install(owner: replacement) { wheelValues.append($0.value); wheelRequests.append($0) }
        let wheelCoordinator = ReaderOverviewScroller.Coordinator(overview: isolated)
        wheelCoordinator.scroll(by: -30)
        wheelCoordinator.scroll(by: -30)
        wheelCoordinator.scroll(by: -30)
        require(wheelValues.count == 3 && abs(wheelValues[2] - 0.4) < 0.001,
                "wheel deltas accumulate while rendered measurements are delayed")
        wheelCoordinator.scroll(by: .nan)
        require(wheelValues.count == 3, "invalid wheel deltas cannot change the document")
        isolated.update(owner: replacement, offset: 60, viewport: 600, height: 900, markers: [:],
                        acknowledging: wheelRequests[0].id)
        require(isolated.currentRequest == wheelRequests[2], "older measurements cannot acknowledge newer native input")
        isolated.failScroll(owner: replacement, requestID: wheelRequests[0].id)
        require(isolated.currentRequest == wheelRequests[2], "older failures cannot clear newer native input")
        // A later document wheel event can move beyond a native request before its frame is reported.
        isolated.update(owner: replacement, offset: 150, viewport: 600, height: 900, markers: [:],
                        acknowledging: wheelRequests[2].id)
        try await wait { isolated.request == nil && isolated.geometry?.value == 0.5 }
        require(isolated.currentRequest == nil, "acknowledgement follows measured position without freezing a requested value")
        print("DOCKED_SIDEBAR=PASS OPEN_WITHOUT_SCROLL=PASS EXPLICIT_REVEAL=PASS RESOLUTION_READING_POSITION=PASS CONTINUOUS_SCROLL=PASS KNOB_TRACKING=PASS READER_MODE_LIFECYCLE=PASS UNIFIED_SCROLL_OVERVIEW=PASS NATIVE_READER_RAIL=PASS LINE_LOCATIONS=PASS SHARED_DRAFT=PASS STABLE_READER_WIDTH=PASS COMPACT_RESIZE=PASS SOURCE_PRESENTATION=PASS STALE_REVISION=PASS")
    }

    /// Checks the empty list inside the complete reader with the production window and toolbar.
    /// Quits and relaunches the application model on one data directory. The core admits one workbench per
    /// directory, so the old model releases its workbench first; retry briefly while SwiftUI drops its last references.
    @MainActor private static func relaunch(_ old: WorkbenchViewModel, name: String, state: URL, specificationID: String,
                                            present: (WorkbenchViewModel) -> Void) async throws -> WorkbenchViewModel {
        old.closeWorkbench()
        let model = WorkbenchViewModel(arguments: [name, "--data-directory", state.path])
        for _ in 0..<100 {
            await model.start()
            guard case .inUse? = model.storeRefusal else { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        require(model.workbench != nil, "relaunched model must open the data directory: \(String(describing: model.storeRefusal))")
        present(model)
        model.select(.specification(specificationID))
        try await wait { model.documentSnapshot != nil && model.conversations != nil }
        return model
    }

    @MainActor private static func checkEmptyList(_ model: WorkbenchViewModel) async throws {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1280, height: 820),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        window.toolbarStyle = .unified
        window.titleVisibility = .hidden
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let hosting = NSHostingController(rootView: WorkbenchView(model: model).frame(minWidth: 900, minHeight: 600))
        hosting.sizingOptions = [.minSize]
        window.contentViewController = hosting
        NSApp.setActivationPolicy(.regular)
        window.makeKeyAndOrderFront(nil)
        model.isInlineChatRailExpanded = true
        try await wait { findWebView(window.contentView) != nil }
        guard let web = findWebView(window.contentView) else { fatalError("missing empty reader") }
        for size in [NSSize(width: 1280, height: 820), NSSize(width: 900, height: 600)] {
            window.setContentSize(size)
            for docked in [true, false] {
                model.isInlineChatRailDocked = docked
                for filter in [InlineChatStatusFilter.all, .resolved] {
                    model.inlineChatStatusFilter = filter
                    try await Task.sleep(for: .milliseconds(350))
                    guard let pin = accessibilityElement(window, identifier: "dock-inline-chat-rail"),
                          pin.responds(to: NSSelectorFromString("accessibilityFrame")),
                          let pinFrame = pin.value(forKey: "accessibilityFrame") as? NSValue else {
                        fatalError("missing empty list header geometry")
                    }
                    let readerFrame = window.convertToScreen(web.convert(web.bounds, to: nil))
                    let headerOffset = readerFrame.maxY - pinFrame.rectValue.maxY
                    require(headerOffset >= 0 && headerOffset < 40,
                            "empty \(filter.rawValue) header stays at the reader top, docked=\(docked), size=\(size): \(headerOffset)")
                    require(window.toolbar != nil && web.frame.width >= 360,
                            "empty list leaves the production toolbar and document available")
                }
            }
        }
    }

    /// SwiftUI accessibility nodes expose AppKit selectors without formal protocol conformance.
    @MainActor private static func accessibilityElement(_ value: Any, identifier: String, depth: Int = 0) -> NSObject? {
        guard depth < 40, let node = value as? NSObject else { return nil }
        let idSelector = NSSelectorFromString("accessibilityIdentifier")
        if node.responds(to: idSelector),
           node.perform(idSelector)?.takeUnretainedValue() as? String == identifier { return node }
        let childrenSelector = NSSelectorFromString("accessibilityChildren")
        guard node.responds(to: childrenSelector),
              let children = node.perform(childrenSelector)?.takeUnretainedValue() as? [Any] else { return nil }
        for child in children {
            if let found = accessibilityElement(child, identifier: identifier, depth: depth + 1) { return found }
        }
        return nil
    }

    @MainActor private static func findTranscript(_ view: NSView?) -> ConversationTranscriptScrollView? {
        guard let view else { return nil }
        if let transcript = view as? ConversationTranscriptScrollView { return transcript }
        for child in view.subviews {
            if let transcript = findTranscript(child) { return transcript }
        }
        return nil
    }

    @MainActor private static func findResizeGrip(_ view: NSView?, axis: ReaderRailResizeGrip.Axis) -> ReaderRailResizeGrip.Grip? {
        guard let view else { return nil }
        if let grip = view as? ReaderRailResizeGrip.Grip, grip.axis == axis { return grip }
        for child in view.subviews {
            if let grip = findResizeGrip(child, axis: axis) { return grip }
        }
        return nil
    }

    @MainActor private static func findOverviewScroller(_ view: NSView?) -> NSScroller? {
        guard let view else { return nil }
        if let scroller = view as? NSScroller, scroller.accessibilityIdentifier() == "document-overview-scroller" {
            return scroller
        }
        for child in view.subviews {
            if let scroller = findOverviewScroller(child) { return scroller }
        }
        return nil
    }

    @MainActor private static func findSourceTextView(_ view: NSView?) -> NSTextView? {
        guard let view else { return nil }
        if let text = view as? NSTextView, text.string.hasPrefix("# Reader review") { return text }
        for child in view.subviews {
            if let text = findSourceTextView(child) { return text }
        }
        return nil
    }

    @MainActor private static func findWebView(_ view: NSView?) -> WKWebView? {
        guard let view else { return nil }
        if let web = view as? WKWebView { return web }
        for child in view.subviews {
            if let web = findWebView(child) { return web }
        }
        return nil
    }

    @MainActor private static func wait(file: StaticString = #fileID, line: UInt = #line,
                                        diagnostic: (() -> String)? = nil, _ condition: () -> Bool) async throws {
        for _ in 0..<120 {
            if condition() { return }
            try await Task.sleep(for: .milliseconds(50))
        }
        fatalError("Native rail check timed out at \(file):\(line): \(diagnostic?() ?? "")")
    }
    private static func require(_ condition: Bool, _ message: String) {
        if !condition { fatalError(message) }
    }
}
