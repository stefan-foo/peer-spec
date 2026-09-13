import AppKit
import SwiftUI

/// Chooses the native project summary, unavailable-spec repair, or active reader detail.
struct WorkbenchDetail: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        if let project = model.selectedProject {
            ProjectOverview(model: model, project: project)
        } else if let specification = model.selectedSpecification,
                  !specification.available {
            UnavailableSpecificationDetail(model: model, specification: specification)
        } else {
            ReaderDetail(model: model)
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
                LabeledContent("Specifications", value: String(project.specifications.count))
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
        .navigationTitle(project.label)
        .accessibilityIdentifier("project-overview")
    }
}

/// Keeps locate and discovery repair actions available for retained missing specifications.
private struct UnavailableSpecificationDetail: View {
    @ObservedObject var model: WorkbenchViewModel
    let specification: SpecificationRow

    var body: some View {
        ContentUnavailableView {
            Label("Specification Unavailable", systemImage: "doc.badge.ellipsis")
        } description: {
            Text(specification.path)
                .textSelection(.enabled)
        } actions: {
            Button("Locate…") { model.chooseAndRepairSpecification(specification) }
                .buttonStyle(.borderedProminent)
                .accessibilityIdentifier("locate-specification")
            if let projectID = specification.projectId,
               let project = model.catalog?.projects.first(where: { $0.id == projectID }) {
                Button("Review Specification Locations…") { model.showRootSettings(for: project) }
                    .buttonStyle(.bordered)
            }
        }
        .navigationTitle(specification.title)
    }
}

/// Presents formatted content, exact source and a native outline for the active document.
struct ReaderDetail: View {
    @ObservedObject var model: WorkbenchViewModel
    @State private var sourceSelection: NSRange?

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
                RasterAssetView(asset: asset)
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
        .navigationTitle(model.selectedDocument?.title ?? "Reader")
        .toolbar {
            ToolbarItemGroup {
                Picker("Presentation", selection: Binding(
                    get: { model.readerMode },
                    set: { value in model.setReaderMode(value) }
                )) {
                    ForEach(ReaderMode.allCases) { mode in
                        Text(mode.rawValue).tag(mode)
                    }
                }
                .pickerStyle(.segmented)
                .frame(width: 150)
                .disabled(model.documentSnapshot == nil)
                .accessibilityIdentifier("reader-mode")

                if model.readerMode == .source {
                    Button("Discuss Selection") {
                        guard let range = sourceSelection, let snapshot = model.documentSnapshot else { return }
                        model.startSourceDiscussion(snapshot: snapshot, range: range)
                    }
                    .disabled(sourceSelection?.length == nil || sourceSelection?.length == 0)
                }
                Button {
                    model.isOutlineVisible.toggle()
                } label: {
                    Label("Outline", systemImage: "list.bullet.indent")
                }
                .help(model.isOutlineVisible ? "Hide Outline" : "Show Outline")
                .disabled(model.documentSnapshot?.outline.isEmpty != false)
                .accessibilityIdentifier("toggle-outline")
            }
        }
    }

    @ViewBuilder
    private func document(_ snapshot: DocumentSnapshot, key: DocumentKey) -> some View {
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
                        selectionChanged: { sourceSelection = $0 }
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
                .frame(minWidth: 170, idealWidth: 220, maxWidth: 300)
                .accessibilityLabel("Document Outline")
                .accessibilityIdentifier("document-outline")
            }
        }
        .id(key)
    }
}

/// Decodes bounded core-provided raster bytes with native image support.
private struct RasterAssetView: View {
    let asset: AssetData

    var body: some View {
        if let image = NSImage(data: Data(asset.bytes)) {
            ScrollView([.horizontal, .vertical]) {
                Image(nsImage: image)
                    .resizable()
                    .interpolation(.high)
                    .scaledToFit()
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
    let selectionChanged: @MainActor (NSRange?) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(position: $position, selectionChanged: selectionChanged)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSScrollView()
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
        textView.usesFindPanel = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.font = .monospacedSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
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
        selectionChanged(nil)
        DispatchQueue.main.async { scrollView.contentView.scroll(to: position) }
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        context.coordinator.selectionChanged = selectionChanged
        if context.coordinator.revision != revision {
            selectionChanged(nil)
            context.coordinator.revision = revision
            textView.string = source
            scrollView.contentView.scroll(to: position)
        }
    }

    static func dismantleNSView(_ scrollView: NSScrollView, coordinator: Coordinator) {
        coordinator.position.wrappedValue = scrollView.contentView.bounds.origin
        coordinator.stopObserving()
    }

    /// Records native source scrolling for the represented document lifetime.
    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var position: Binding<CGPoint>
        var revision = ""
        private var observer: NSObjectProtocol?

        var selectionChanged: @MainActor (NSRange?) -> Void
        init(position: Binding<CGPoint>, selectionChanged: @escaping @MainActor (NSRange?) -> Void) {
            self.position = position
            self.selectionChanged = selectionChanged
        }
        func textViewDidChangeSelection(_ notification: Notification) {
            guard let view = notification.object as? NSTextView else { return }
            let range = view.selectedRange()
            selectionChanged(range.location == NSNotFound || range.length == 0 ? nil : range)
        }

        func observe(_ clipView: NSClipView) {
            observer = NotificationCenter.default.addObserver(
                forName: NSView.boundsDidChangeNotification,
                object: clipView,
                queue: .main
            ) { [weak self, weak clipView] _ in
                MainActor.assumeIsolated {
                    guard let self, let clipView else { return }
                    self.position.wrappedValue = clipView.bounds.origin
                }
            }
        }

        func stopObserving() {
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
        }

    }
}
