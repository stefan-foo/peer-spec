import AppKit
import SwiftUI

/// Shows the active specification's supported document inventory in the middle column.
struct DocumentColumn: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        Group {
            if let project = model.selectedProject {
                projectOverview(project)
            } else if let specification = model.selectedSpecification {
                documentList(specification)
            } else {
                ContentUnavailableView(
                    "Choose a Project or Specification",
                    systemImage: "sidebar.left",
                    description: Text("Select a specification to browse its files.")
                )
            }
        }
        .navigationTitle(model.selectedSpecification?.title ?? model.selectedProject?.label ?? "Documents")
    }

    private func projectOverview(_ project: ProjectRow) -> some View {
        List {
            Section("Project") {
                LabeledContent("Folder", value: project.path)
                LabeledContent("Specifications", value: String(project.specifications.count))
            }
            Section("Discovery Roots") {
                ForEach(project.roots, id: \.self) { root in
                    Label(root, systemImage: "folder")
                }
                Button("Edit Roots…") { model.showRootSettings(for: project) }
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

    @ViewBuilder
    private func documentList(_ specification: SpecificationRow) -> some View {
        if !specification.available {
            ContentUnavailableView {
                Label("Specification Unavailable", systemImage: "doc.badge.ellipsis")
            } description: {
                Text(specification.path)
                    .textSelection(.enabled)
            } actions: {
                Button("Locate…") { model.chooseAndRepairSpecification(specification) }
                    .accessibilityIdentifier("locate-specification")
                if let projectID = specification.projectId,
                   let project = model.catalog?.projects.first(where: { $0.id == projectID }) {
                    Button("Review Discovery Roots…") { model.showRootSettings(for: project) }
                }
            }
        } else if model.isLoadingDocuments && model.documents.isEmpty {
            ProgressView("Loading documents…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if model.documents.isEmpty {
            ContentUnavailableView(
                "No Supported Documents",
                systemImage: "doc",
                description: Text(model.documentFailure ?? "This specification has no supported files.")
            )
        } else {
            List(selection: Binding(
                get: { model.selectedDocumentPath },
                set: { value in model.selectDocument(path: value) }
            )) {
                ForEach(model.documents, id: \.relativePath) { document in
                    Label {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(document.title)
                            Text(document.relativePath)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    } icon: {
                        Image(systemName: icon(for: document.kind))
                    }
                    .tag(document.relativePath)
                    .help("\(document.relativePath) · \(ByteCountFormatter.string(fromByteCount: Int64(document.size), countStyle: .file))")
                }
            }
            .accessibilityIdentifier("document-list")
        }
    }

    private func icon(for kind: DocumentKind) -> String {
        switch kind {
        case .markdown: "doc.richtext"
        case .image: "photo"
        case .unsupported: "questionmark.square.dashed"
        }
    }
}

/// Presents formatted content, exact source and a native outline for the active document.
struct ReaderDetail: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        Group {
            if model.isLoadingDocument {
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
                        requestedAnchor: model.requestedOutlineAnchor,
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
                        )
                    )
                }
            }
            .frame(minWidth: 360, maxWidth: .infinity, maxHeight: .infinity)

            if model.isOutlineVisible, !snapshot.outline.isEmpty {
                List(snapshot.outline, id: \.anchor) { entry in
                    Button {
                        model.requestOutline(entry)
                    } label: {
                        Text(entry.title)
                            .lineLimit(2)
                            .padding(.leading, CGFloat(max(0, Int(entry.level) - 1)) * 10)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .buttonStyle(.plain)
                    .help("Source byte \(entry.startUtf8)")
                }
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

    func makeCoordinator() -> Coordinator {
        Coordinator(position: $position)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSScrollView()
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = .textBackgroundColor

        let textView = NSTextView()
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
        DispatchQueue.main.async { scrollView.contentView.scroll(to: position) }
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = scrollView.documentView as? NSTextView else { return }
        if context.coordinator.revision != revision {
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
    final class Coordinator {
        var position: Binding<CGPoint>
        var revision = ""
        private var observer: NSObjectProtocol?

        init(position: Binding<CGPoint>) {
            self.position = position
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
