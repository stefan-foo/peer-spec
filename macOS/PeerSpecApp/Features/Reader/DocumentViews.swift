import AppKit
import SwiftUI

/// Chooses the native project summary, unavailable-spec repair, or active reader detail.
struct WorkbenchDetail: View {
    @ObservedObject var model: WorkbenchViewModel

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geometry in
            ZStack {
                if model.isChatVisible, let specification = model.selectedSpecification,
                   let conversations = model.conversations {
                    DiscussionNavigator(workspace: conversations, specificationID: specification.id,
                        revealAnchor: { model.isChatVisible = false; model.revealDiscussionAnchor($0) },
                        requestReattachment: { model.isChatVisible = false; model.beginReattachingDiscussion($0) },
                        openInlineDiscussion: { session in Task { await model.openInlineDiscussion(session) } })
                        .background(Color(nsColor: .windowBackgroundColor))
                        .environment(\.dismissDiscussion, { model.isChatVisible = false })
                        .onExitCommand { model.isChatVisible = false }
                        .transaction { $0.animation = nil }
                        .transition(reduceMotion ? .opacity : .move(edge: .trailing))
                        .zIndex(1)
                } else {
                    Group {
                        if let project = model.selectedProject {
                            ProjectOverview(model: model, project: project)
                        } else if let specification = model.selectedSpecification,
                                  !specification.available {
                            UnavailableSpecificationDetail(model: model, specification: specification)
                        } else {
                            ReaderDetail(model: model)
                        }
                    }
                    .transaction { $0.animation = nil }
                    .transition(.opacity)
                }
            }
            .frame(width: geometry.size.width, height: geometry.size.height)
            // Keep the native split view off the safe-area edge so SwiftUI does not
            // extend it beneath the titlebar and hide its first row.
            .padding(.top, 1)
            .clipped()
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.22), value: model.isChatVisible)
        }
    }
}

/// Summarizes the selected project without occupying a permanent navigation column.
private struct ProjectOverview: View {
    @ObservedObject var model: WorkbenchViewModel
    let project: ProjectRow

    var body: some View {
        List {
            Section("Project") {
                LabeledContent("Folder", value: project.path)
                LabeledContent("Specifications", value: String(project.specifications.filter(\.available).count))
            }
            Section("Specification Locations") {
                if project.roots.isEmpty {
                    Label("Automatic discovery is off", systemImage: "pause.circle")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(project.roots, id: \.self) { root in
                        Label(root, systemImage: "folder")
                    }
                }
                Button(project.roots.isEmpty ? "Configure Locations…" : "Edit Locations…") {
                    model.showRootSettings(for: project)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
            if !project.warnings.isEmpty {
                Section("Needs Attention") {
                    ForEach(Array(project.warnings.enumerated()), id: \.offset) { _, warning in
                        Label(warning, systemImage: "exclamationmark.triangle.fill")
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
            }
        }
        .accessibilityIdentifier("project-overview")
    }
}

/// Keeps locate and discovery repair actions available for retained missing specifications.
private struct UnavailableSpecificationDetail: View {
    @ObservedObject var model: WorkbenchViewModel
    let specification: SpecificationRow

    var body: some View {
        ContentUnavailableView {
            Label("Archived Specification", systemImage: "archivebox")
        } description: {
            VStack(spacing: 8) {
                Text("This folder is no longer available. Its saved discussions and captured history are retained. It will return to the project tree when discovered again.")
                Text(specification.path).textSelection(.enabled)
            }
        } actions: {
            Button("View Discussions") { model.isChatVisible = true }
                .buttonStyle(.borderedProminent)
            Button("Locate…") { model.chooseAndRepairSpecification(specification) }
                .buttonStyle(.bordered)
                .accessibilityIdentifier("locate-specification")
            if let projectID = specification.projectId,
               let project = model.catalog?.projects.first(where: { $0.id == projectID }) {
                Button("Review Specification Locations…") { model.showRootSettings(for: project) }
                    .buttonStyle(.bordered)
            }
        }
    }
}

/// Presents formatted content, exact source and a native outline for the active document.
struct ReaderDetail: View {
    @ObservedObject var model: WorkbenchViewModel
    @State private var sourceSelection: NSRange?
    @State private var sourceSelectionGeometry: RenderedDiscussionGeometry?
    @State private var renderedSelection: RenderedSelection?
    @State private var renderedSelectionGeometry: RenderedDiscussionGeometry?
    @State private var selectionGeneration: UInt64 = 0

    private var fallbackFocusedDiscussionBinding: Binding<Bool> {
        Binding(
            get: { model.readerMode != .read && model.focusedDiscussion != nil && model.focusedDiscussionGeometry == nil },
            set: { if !$0 { model.dismissFocusedDiscussion() } }
        )
    }

    var body: some View {
        Group {
            if model.isLoadingDocuments && model.documents.isEmpty {
                ProgressView("Loading files…")
            } else if model.documents.isEmpty, let specification = model.selectedSpecification {
                ContentUnavailableView(
                    "No Supported Documents",
                    systemImage: "doc",
                    description: Text(model.documentFailure ?? "\(specification.title) has no supported files.")
                )
            } else if model.isLoadingDocument {
                ProgressView("Loading document…")
            } else if let failure = model.documentFailure {
                ContentUnavailableView {
                    Label("Document Unavailable", systemImage: "exclamationmark.triangle")
                } description: {
                    VStack(spacing: 8) {
                        if let path = model.selectedDocumentPath {
                            Text(path).font(.headline).textSelection(.enabled)
                        }
                        Text(failure).textSelection(.enabled)
                    }
                }
            } else if let asset = model.selectedAsset {
                RasterAssetView(asset: asset, zoom: model.readerZoom)
            } else if let snapshot = model.documentSnapshot,
                      let specification = model.selectedSpecification,
                      let path = model.selectedDocumentPath {
                document(snapshot, key: DocumentKey(
                    specificationID: specification.id,
                    relativePath: path
                ))
            } else {
                ContentUnavailableView(
                    "Choose a Document",
                    systemImage: "doc.text.magnifyingglass",
                    description: Text("Select a supported file to read its saved content.")
                )
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            if model.documentChangedOnDisk {
                HStack {
                    Text("This document has changed on disk.")
                    Spacer()
                    Button("Reload", action: model.reloadOpenDocument)
                }
                .font(.callout)
                .padding(8)
                .background(.bar)
                .accessibilityIdentifier("document-changed-on-disk")
            }
        }
        .overlay(alignment: .top) {
            if let reveal = model.sourceReveal,
               let snapshot = model.documentSnapshot,
               reveal.relativePath == snapshot.relativePath,
               reveal.revision != snapshot.revision {
                Label("The source changed after this location was resolved. Open the reference or refresh the discussion attachment again.", systemImage: "exclamationmark.triangle")
                    .padding(10)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
                    .padding()
            }
        }
        .onChange(of: model.documentGeneration) { _, _ in
            sourceSelection = nil
            sourceSelectionGeometry = nil
            renderedSelection = nil
            renderedSelectionGeometry = nil
        }
        .task(id: model.selectedSpecification?.id) {
            guard let specificationID = model.selectedSpecification?.id else { return }
            await model.loadDiscussions(specificationID: specificationID)
        }
        .popover(isPresented: fallbackFocusedDiscussionBinding, attachmentAnchor: .rect(.bounds), arrowEdge: .trailing) {
            if let session = model.focusedDiscussion {
                InlineDiscussionPopover(
                    session: session,
                    dismiss: { model.dismissFocusedDiscussion() },
                    detach: { model.conversations?.detach(session) },
                    revealAnchor: { model.revealDiscussionAnchor($0) },
                    requestReattachment: { model.beginReattachingDiscussion($0) }
                )
                .frame(width: 440)
                .frame(minHeight: 360, idealHeight: 600, maxHeight: 720)
            }
        }
        .toolbar {
            if sourceSelection != nil || renderedSelection != nil || model.discussionToReattach != nil {
                ToolbarItemGroup(placement: .navigation) {
                    Button {
                        guard let snapshot = model.documentSnapshot else { return }
                        if model.readerMode == .source, let range = sourceSelection {
                            model.startSourceDiscussion(
                                snapshot: snapshot,
                                range: range,
                                geometry: sourceSelectionGeometry
                            )
                        } else if let selection = renderedSelection {
                            model.startRenderedDiscussion(
                                snapshot: snapshot,
                                selection: selection,
                                geometry: renderedSelectionGeometry,
                                generation: selectionGeneration
                            )
                        }
                    } label: {
                        Label(model.discussionToReattach == nil ? "Discuss Selection" : "Reattach Here", systemImage: "text.bubble")
                    }
                    .help(model.discussionToReattach == nil ? "Discuss selected text or diagram" : "Reattach this discussion to the selection")
                    .disabled(model.readerMode == .source ? sourceSelection == nil : renderedSelection == nil)
                    if model.discussionToReattach != nil {
                        Button("Cancel Reattachment") { model.discussionToReattach = nil }
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func document(_ snapshot: DocumentSnapshot, key: DocumentKey) -> some View {
        let discussionMarkers = markers(for: snapshot)
        HSplitView {
            Group {
                switch model.readerMode {
                case .read:
                    RenderedDocumentView(
                        html: snapshot.html,
                        revision: snapshot.revision,
                        requestedOutline: model.requestedOutline,
                        generation: model.documentGeneration,
                        position: Binding(
                            get: { model.readingPosition(for: key, mode: .read) },
                            set: { model.setReadingPosition($0, for: key, mode: .read) }
                        ),
                        zoom: Binding(get: { model.readerZoom }, set: { model.setReaderZoom($0) }),
                        assetLoader: { resourceID, generation in
                            try await model.loadCapturedAsset(
                                resourceID: resourceID,
                                generation: generation
                            )
                        },
                        documentLink: { relativePath, fragment, generation in
                            model.openDocumentLink(
                                relativePath: relativePath,
                                fragment: fragment,
                                generation: generation
                            )
                        },
                        selectionChanged: { selection, geometry, generation in
                            guard generation == model.documentGeneration else { return }
                            renderedSelection = selection
                            selectionGeneration = generation
                            renderedSelectionGeometry = geometry
                        },
                        discussionMarkers: discussionMarkers,
                        markerSelected: { markerID, geometry, generation in
                            guard let marker = discussionMarkers.first(where: { $0.id == markerID }) else { return }
                            model.openDiscussionMarker(
                                markerID: markerID,
                                marker: marker,
                                snapshot: snapshot,
                                geometry: geometry,
                                generation: generation
                            )
                        },
                        focusedDiscussion: model.focusedDiscussion,
                        discussionRevealID: model.discussionRevealID,
                        focusedDiscussionGeometry: model.focusedDiscussionGeometry,
                        dismissFocusedDiscussion: { model.dismissFocusedDiscussion() },
                        detachFocusedDiscussion: { session in
                            model.conversations?.detach(session)
                        },
                        revealFocusedDiscussionAnchor: { model.revealDiscussionAnchor($0) },
                        requestFocusedDiscussionReattachment: { model.beginReattachingDiscussion($0) },
                        sourceSnapshot: snapshot,
                        discussionSessions: (model.conversations?.draftIDs[snapshot.specificationId] ?? [])
                            .compactMap { model.conversations?.sessions[$0] },
                        startDiscussion: { selection, geometry, generation in
                            model.startRenderedDiscussion(snapshot: snapshot, selection: selection,
                                                          geometry: geometry, generation: generation)
                        }
                    )
                case .source:
                    SourceDocumentView(
                        source: snapshot.source,
                        revision: snapshot.revision,
                        position: Binding(
                            get: { model.readingPosition(for: key, mode: .source) },
                            set: { model.setReadingPosition($0, for: key, mode: .source) }
                        ),
                        zoom: model.readerZoom,
                        magnify: { model.setReaderZoom(model.readerZoom * $0) },
                        reveal: model.sourceReveal?.relativePath == snapshot.relativePath ? model.sourceReveal : nil,
                        selectionChanged: { selection, geometry in
                            sourceSelection = selection
                            sourceSelectionGeometry = geometry
                        },
                        focusedDiscussion: model.focusedDiscussion,
                        focusedDiscussionGeometry: model.focusedDiscussionGeometry,
                        dismissFocusedDiscussion: { model.dismissFocusedDiscussion() },
                        detachFocusedDiscussion: { session in
                            model.conversations?.detach(session)
                        },
                        revealFocusedDiscussionAnchor: { model.revealDiscussionAnchor($0) },
                        requestFocusedDiscussionReattachment: { model.beginReattachingDiscussion($0) }
                    )
                }
            }
            .frame(minWidth: 360, maxWidth: .infinity, maxHeight: .infinity)

            if model.isOutlineVisible, !snapshot.outline.isEmpty {
                List(selection: Binding<String?>(
                    get: { nil },
                    set: { anchor in
                        guard let anchor,
                              let entry = snapshot.outline.first(where: { $0.anchor == anchor }) else { return }
                        model.requestOutline(entry)
                    }
                )) {
                    ForEach(snapshot.outline, id: \.anchor) { entry in
                        Text(entry.title)
                            .lineLimit(2)
                            .padding(.leading, CGFloat(max(0, Int(entry.level) - 1)) * 10)
                            .tag(entry.anchor)
                            .help("Source byte \(entry.startUtf8)")
                    }
                }
                .listStyle(.sidebar)
                .frame(minWidth: 340, idealWidth: 420, maxWidth: 600)
                .layoutPriority(1)
                .accessibilityLabel("Document Outline")
                .accessibilityIdentifier("document-outline")
            }
        }
        .id(key)
    }

    /// Maps only current core-verified attachment ranges to generated source spans for renderer decoration.
    private func markers(for snapshot: DocumentSnapshot) -> [RenderedDiscussionMarker] {
        guard let workspace = model.conversations else { return [] }
        return (workspace.draftIDs[snapshot.specificationId] ?? []).compactMap { draftID in
            guard let session = workspace.sessions[draftID],
                  session.saved.scope == .inline,
                  let anchor = session.anchor,
                  case let .attached(path, revision, start, end) = anchor.attachment,
                  path == snapshot.relativePath,
                  revision == snapshot.revision,
                  start < end,
                  let index = snapshot.sourceSpans.indices.first(where: { index in
                      let span = snapshot.sourceSpans[index]
                      return span.startUtf8 < end && start < span.endUtf8
                  }) else { return nil }
            return RenderedDiscussionMarker(id: session.id, spanIndex: index)
        }
    }
}

/// One native thread displayed over its source context; browsing all threads remains an explicit action.
struct InlineDiscussionPopover: View {
    @ObservedObject var session: ConversationSession
    let dismiss: @MainActor () -> Void
    let detach: @MainActor () -> Void
    let revealAnchor: (@MainActor (DiscussionAnchor) -> Void)?
    let requestReattachment: (@MainActor (ConversationSession) -> Void)?

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                NativeCloseButton(label: "Close inline discussion", action: dismiss)
                Spacer()
                if let conversation = session.conversation {
                    Button { session.toggleResolution() } label: {
                        Label(
                            conversation.resolved ? "Reopen" : "Resolve",
                            systemImage: conversation.resolved ? "arrow.uturn.backward" : "checkmark.circle"
                        )
                        .labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(conversation.resolved ? "Reopen discussion" : "Resolve discussion")
                    .help(conversation.resolved ? "Reopen discussion" : "Resolve discussion")
                    .disabled(session.isClosing)
                }
                Button(role: .destructive, action: session.requestDeletion) {
                    Label("Delete discussion", systemImage: "trash").labelStyle(.iconOnly)
                }
                .buttonStyle(.borderless)
                .help("Delete discussion")
                .disabled(!session.canRequestDeletion)
                DiscussionWindowMenu(session: session, openWindow: detach)

            }
            .controlSize(.small)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(Color.primary.opacity(0.025))
            Divider()
            ConversationEditor(
                session: session,
                revealAnchor: revealAnchor,
                requestReattachment: requestReattachment,
                presentation: .inline,
                showsMessageActions: false
            )
            .id(session.id)
            .padding(10)
        }
        .onExitCommand(perform: dismiss)
        .background(Color(nsColor: .windowBackgroundColor))
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

/// Decodes bounded core-provided raster bytes with native image support.
private struct RasterAssetView: View {
    let asset: AssetData
    let zoom: CGFloat

    var body: some View {
        if let image = NSImage(data: Data(asset.bytes)) {
            ScrollView([.horizontal, .vertical]) {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: image.size.width * zoom, height: image.size.height * zoom)
                    .padding()
                    .accessibilityLabel("Specification image")
            }
            .background(Color(nsColor: .textBackgroundColor))
        } else {
            ContentUnavailableView(
                "Image Unavailable",
                systemImage: "photo.badge.exclamationmark",
                description: Text("The captured \(asset.mimeType) bytes could not be decoded by macOS.")
            )
        }
    }
}

/// Read-only AppKit source view that preserves selection and scroll position without altering bytes.
struct SourceDocumentView: NSViewRepresentable {
    let source: String
    let revision: String
    @Binding var position: CGPoint
    var zoom: CGFloat = 1
    var magnify: @MainActor (CGFloat) -> Void = { _ in }
    var reveal: SourceRevealRequest?
    let selectionChanged: @MainActor (NSRange?, RenderedDiscussionGeometry?) -> Void
    var focusedDiscussion: ConversationSession? = nil
    var focusedDiscussionGeometry: RenderedDiscussionGeometry? = nil
    var dismissFocusedDiscussion: @MainActor () -> Void = {}
    var detachFocusedDiscussion: @MainActor (ConversationSession) -> Void = { _ in }
    var revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)? = nil
    var requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)? = nil

    func makeCoordinator() -> Coordinator {
        Coordinator(
            position: $position,
            selectionChanged: selectionChanged,
            focusedDiscussion: focusedDiscussion,
            focusedDiscussionGeometry: focusedDiscussionGeometry,
            dismissFocusedDiscussion: dismissFocusedDiscussion,
            detachFocusedDiscussion: detachFocusedDiscussion,
            revealFocusedDiscussionAnchor: revealFocusedDiscussionAnchor,
            requestFocusedDiscussionReattachment: requestFocusedDiscussionReattachment
        )
    }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = SourceScrollView()
        scrollView.magnifySource = magnify
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = .textBackgroundColor

        let textView = NSTextView()
        textView.delegate = context.coordinator
        textView.isEditable = false
        textView.isSelectable = true
        textView.isRichText = false
        textView.usesFindBar = true
        textView.isIncrementalSearchingEnabled = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize * zoom, weight: .regular)
        textView.textContainerInset = NSSize(width: 14, height: 14)
        textView.minSize = .zero
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = true
        textView.autoresizingMask = [.width]
        textView.textContainer?.widthTracksTextView = false
        scrollView.documentView = textView

        scrollView.contentView.postsBoundsChangedNotifications = true
        context.coordinator.observe(scrollView.contentView)
        textView.string = source
        context.coordinator.revision = revision
        selectionChanged(nil, nil)
        let coordinator = context.coordinator
        DispatchQueue.main.async {
            if coordinator.revealID == nil { scrollView.contentView.scroll(to: position) }
        }
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        (scrollView as? SourceScrollView)?.magnifySource = magnify
        let fontSize = NSFont.systemFontSize * zoom
        if textView.font?.pointSize != fontSize {
            textView.font = .monospacedSystemFont(ofSize: fontSize, weight: .regular)
        }
        context.coordinator.selectionChanged = selectionChanged
        context.coordinator.focusedDiscussion = focusedDiscussion
        context.coordinator.focusedDiscussionGeometry = focusedDiscussionGeometry
        context.coordinator.dismissFocusedDiscussion = dismissFocusedDiscussion
        context.coordinator.detachFocusedDiscussion = detachFocusedDiscussion
        context.coordinator.revealFocusedDiscussionAnchor = revealFocusedDiscussionAnchor
        context.coordinator.requestFocusedDiscussionReattachment = requestFocusedDiscussionReattachment
        if context.coordinator.revision != revision {
            selectionChanged(nil, nil)
            context.coordinator.invalidateFocusedPlacement()
            context.coordinator.revision = revision
            textView.string = source
            scrollView.contentView.scroll(to: position)
        }
        if let reveal, reveal.id != context.coordinator.revealID, reveal.revision == revision,
           let range = reveal.range(in: source) {
            context.coordinator.revealID = reveal.id
            textView.setSelectedRange(range)
            textView.scrollRangeToVisible(range)
            let coordinator = context.coordinator
            // Sheet dismissal and first insertion can precede window attachment. Focus the actual
            // source selection on the next UI turn so a citation has a visible native highlight.
            DispatchQueue.main.async { [weak textView, weak coordinator] in
                guard let textView, coordinator?.revealID == reveal.id,
                      coordinator?.revision == revision else { return }
                textView.window?.makeFirstResponder(textView)
                textView.showFindIndicator(for: range)
            }
        }
        context.coordinator.updateInlinePopover(in: scrollView)
    }

    static func dismantleNSView(_ scrollView: NSScrollView, coordinator: Coordinator) {
        coordinator.position.wrappedValue = scrollView.contentView.bounds.origin
        coordinator.stopObserving()
        coordinator.dismissInlinePopover()
    }

    /// Records native source scrolling for the represented document lifetime.
    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var position: Binding<CGPoint>
        var revision = ""
        var revealID: UUID?
        private var observer: NSObjectProtocol?
        private var focusedPlacementID: String?
        private var focusedRange: NSRange?
        private var suppliedFocusedGeometry: RenderedDiscussionGeometry?
        private var focusedPlacementNeedsRefresh = false

        var selectionChanged: @MainActor (NSRange?, RenderedDiscussionGeometry?) -> Void
        var focusedDiscussion: ConversationSession?
        var focusedDiscussionGeometry: RenderedDiscussionGeometry?
        var dismissFocusedDiscussion: @MainActor () -> Void
        var detachFocusedDiscussion: @MainActor (ConversationSession) -> Void
        var revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)?
        var requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)?
        private let inlinePopover: InlineDiscussionPopoverPresenter

        init(
            position: Binding<CGPoint>,
            selectionChanged: @escaping @MainActor (NSRange?, RenderedDiscussionGeometry?) -> Void,
            focusedDiscussion: ConversationSession?,
            focusedDiscussionGeometry: RenderedDiscussionGeometry?,
            dismissFocusedDiscussion: @escaping @MainActor () -> Void,
            detachFocusedDiscussion: @escaping @MainActor (ConversationSession) -> Void,
            revealFocusedDiscussionAnchor: (@MainActor (DiscussionAnchor) -> Void)?,
            requestFocusedDiscussionReattachment: (@MainActor (ConversationSession) -> Void)?
        ) {
            self.position = position
            self.selectionChanged = selectionChanged
            self.focusedDiscussion = focusedDiscussion
            self.focusedDiscussionGeometry = focusedDiscussionGeometry
            self.dismissFocusedDiscussion = dismissFocusedDiscussion
            self.detachFocusedDiscussion = detachFocusedDiscussion
            self.revealFocusedDiscussionAnchor = revealFocusedDiscussionAnchor
            self.requestFocusedDiscussionReattachment = requestFocusedDiscussionReattachment
            inlinePopover = InlineDiscussionPopoverPresenter(dismiss: dismissFocusedDiscussion)
        }
        func textViewDidChangeSelection(_ notification: Notification) {
            guard let view = notification.object as? NSTextView else { return }
            let range = view.selectedRange()
            guard range.location != NSNotFound, range.length > 0 else {
                selectionChanged(nil, nil)
                return
            }
            selectionChanged(range, selectionGeometry(for: view, range: range))
            if focusedRange == range, let scrollView = view.enclosingScrollView {
                updateInlinePopover(in: scrollView)
            }
        }

        private func selectionGeometry(for textView: NSTextView, range: NSRange) -> RenderedDiscussionGeometry? {
            guard let scrollView = textView.enclosingScrollView,
                  let window = textView.window else { return nil }
            let screenRect = textView.firstRect(forCharacterRange: range, actualRange: nil)
            guard !screenRect.isEmpty else { return nil }
            let inWindow = window.convertFromScreen(screenRect)
            let inContent = scrollView.contentView.convert(inWindow, from: nil)
            let bounds = scrollView.contentView.bounds
            guard bounds.width > 0, bounds.height > 0 else { return nil }
            let visible = inContent.intersection(bounds)
            guard visible.width >= 4, visible.height >= 4 else { return nil }
            return RenderedDiscussionGeometry(
                x: (visible.minX - bounds.minX) / bounds.width,
                y: scrollView.contentView.isFlipped
                    ? (visible.minY - bounds.minY) / bounds.height
                    : 1 - (visible.maxY - bounds.minY) / bounds.height,
                width: visible.width / bounds.width,
                height: visible.height / bounds.height
            )
        }

        func updateInlinePopover(in scrollView: NSScrollView) {
            synchronizeFocusedPlacement(in: scrollView)
            guard let session = focusedDiscussion,
                  let geometry = focusedGeometry(in: scrollView),
                  let rect = geometry.rect(in: scrollView.contentView.bounds,
                                           isFlipped: scrollView.contentView.isFlipped) else {
                inlinePopover.dismiss()
                return
            }
            inlinePopover.present(
                session: session,
                relativeTo: rect,
                in: scrollView.contentView,
                dismiss: dismissFocusedDiscussion,
                detach: detachFocusedDiscussion,
                revealAnchor: revealFocusedDiscussionAnchor,
                requestReattachment: requestFocusedDiscussionReattachment
            )
        }

        /// Captures the selected source range only for the focused inline thread; text offsets remain core-owned.
        private func synchronizeFocusedPlacement(in scrollView: NSScrollView) {
            let discussionID = focusedDiscussion?.id
            let changedDiscussion = focusedPlacementID != discussionID
            let changedGeometry = suppliedFocusedGeometry != focusedDiscussionGeometry
            guard changedDiscussion || changedGeometry else { return }
            focusedPlacementID = discussionID
            suppliedFocusedGeometry = focusedDiscussionGeometry
            guard let textView = scrollView.documentView as? NSTextView else {
                focusedRange = nil
                return
            }
            let range = textView.selectedRange()
            focusedRange = range.location != NSNotFound && range.length > 0 ? range : nil
            focusedPlacementNeedsRefresh = false
        }

        private func focusedGeometry(in scrollView: NSScrollView) -> RenderedDiscussionGeometry? {
            guard !focusedPlacementNeedsRefresh else { return nil }
            if let focusedRange,
               let textView = scrollView.documentView as? NSTextView {
                return selectionGeometry(for: textView, range: focusedRange)
            }
            return focusedDiscussionGeometry
        }

        /// Drops old source-view coordinates when their rendered revision changes.
        func invalidateFocusedPlacement() {
            focusedRange = nil
            focusedPlacementNeedsRefresh = true
        }

        func dismissInlinePopover() {
            inlinePopover.dismiss()
        }

        func observe(_ clipView: NSClipView) {
            observer = NotificationCenter.default.addObserver(
                forName: NSView.boundsDidChangeNotification,
                object: clipView,
                queue: .main
            ) { [weak self, weak clipView] _ in
                MainActor.assumeIsolated {
                    guard let self, let clipView, let scrollView = clipView.enclosingScrollView else { return }
                    self.position.wrappedValue = clipView.bounds.origin
                    self.updateInlinePopover(in: scrollView)
                }
            }
        }

        func stopObserving() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
        }

    }
}

/// Scales source typography from a native pinch while leaving text selection coordinates intact.
@MainActor
private final class SourceScrollView: NSScrollView, WorkbenchFindTarget {
    @discardableResult func performFind(_ action: NSTextFinder.Action) -> Bool {
        guard let textView = documentView as? NSTextView else { return false }
        let item = NSMenuItem()
        item.tag = action.rawValue
        window?.makeFirstResponder(textView)
        textView.performFindPanelAction(item)
        return true
    }
    var magnifySource: @MainActor (CGFloat) -> Void = { _ in }

    override func magnify(with event: NSEvent) {
        magnifySource(1 + event.magnification)
    }
}
