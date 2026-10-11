import AppKit
import SwiftUI

/// Native inventory navigation. Conventional documents are shortcuts, never required files.
struct DocumentSwitcher: View {
    @ObservedObject var model: WorkbenchViewModel
    let isCompact: Bool
    @State private var isPresented = false
    @State private var query = ""

    private var quick: [DocumentEntry] {
        ["requirements.md", "design.md", "tasks.md"].compactMap { path in
            model.documents.first { $0.relativePath == path && $0.kind == .markdown }
        }
    }

    var body: some View {
        HStack(spacing: 6) {
            ForEach(quick, id: \.relativePath) { document in
                Button { model.selectDocument(path: document.relativePath) } label: {
                    HStack(spacing: 4) {
                        Text(document.relativePath == "requirements.md" ? "Requirements"
                            : document.relativePath == "design.md" ? "Design" : "Tasks")
                        if model.proposalAffectedPaths.contains(document.relativePath) {
                            Image(systemName: "circle.fill").font(.system(size: 5))
                                .accessibilityLabel("Outstanding changes")
                        }
                    }
                }
                .buttonStyle(.bordered)
                .tint(model.selectedDocumentPath == document.relativePath && !model.isChatVisible ? .accentColor : nil)
                .fixedSize()
                .help(document.relativePath)
                .accessibilityIdentifier("document-quick-\(document.relativePath)")
                .accessibilityAddTraits(model.selectedDocumentPath == document.relativePath ? .isSelected : [])
            }
            Button { query = ""; isPresented.toggle() } label: {
                HStack(spacing: 4) {
                    if !isCompact, let path = model.selectedDocumentPath, !quick.contains(where: { $0.relativePath == path }) {
                        Text(path).lineLimit(1).truncationMode(.middle)
                            .frame(minWidth: 0, idealWidth: 80, maxWidth: 80)
                    } else {
                        Image(systemName: "doc.on.doc")
                    }
                    Image(systemName: "chevron.down").font(.caption2)
                }
            }
            .help(model.selectedDocumentPath ?? "All documents")
            .accessibilityLabel("All documents")
            .accessibilityValue(model.selectedDocumentPath ?? "No document selected")
            .accessibilityIdentifier("document-switcher")
            .popover(isPresented: $isPresented, arrowEdge: .bottom) {
                VStack(spacing: 0) {
                    if model.documents.count > 8 {
                        TextField("Filter documents", text: $query)
                            .textFieldStyle(.roundedBorder).padding(10)
                            .accessibilityIdentifier("document-switcher-filter")
                    }
                    List {
                        ForEach(DocumentNavigation.groups(model.documents, query: query), id: \.title) { group in
                            Section(group.title) {
                                ForEach(group.documents, id: \.relativePath) { document in
                                    Button {
                                        isPresented = false
                                        model.selectDocument(path: document.relativePath)
                                    } label: {
                                        HStack {
                                            Image(systemName: model.selectedDocumentPath == document.relativePath ? "checkmark" : "doc")
                                                .frame(width: 16)
                                            Text(group.title == "Other files" ? document.relativePath : document.title)
                                            Spacer()
                                            if model.proposalAffectedPaths.contains(document.relativePath) {
                                                Image(systemName: "circle.fill").font(.system(size: 6))
                                                    .accessibilityLabel("Outstanding changes")
                                            }
                                        }.contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain).help(document.relativePath)
                                    .accessibilityIdentifier("document-choice-\(document.relativePath)")
                                }
                            }
                        }
                    }.listStyle(.inset)
                }
                .frame(width: 340, height: min(440, CGFloat(model.documents.count * 30 + 90)))
            }
        }
    }
}

/// One ordering shared by the pop-up and Control–Tab, preserving the core inventory within folders.
enum DocumentNavigation {
    /// A labelled section of actual inventory entries, never synthesized documents.
    struct Group {
        let title: String
        let documents: [DocumentEntry]
    }

    static func groups(_ documents: [DocumentEntry], query: String = "") -> [Group] {
        let conventional = ["requirements.md", "design.md", "tasks.md"]
        let markdown = documents.filter { $0.kind == .markdown }
        let top = markdown.filter { !$0.relativePath.contains("/") }.sorted {
            let left = conventional.firstIndex(of: $0.relativePath) ?? 3
            let right = conventional.firstIndex(of: $1.relativePath) ?? 3
            return left != right ? left < right : $0.relativePath < $1.relativePath
        }
        let folders = Dictionary(grouping: markdown.filter { $0.relativePath.contains("/") }) {
            ($0.relativePath as NSString).deletingLastPathComponent
        }
        var groups = [Group(title: "Documents", documents: top)]
        groups += folders.sorted { $0.key < $1.key }.map { Group(title: $0.key, documents: $0.value) }
        groups.append(Group(title: "Other files", documents: documents.filter { $0.kind != .markdown }))
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        return groups.compactMap { group in
            let matches = group.documents.filter { document in
                words.allSatisfy { document.relativePath.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
            }
            return matches.isEmpty ? nil : Group(title: group.title, documents: matches)
        }
    }
}

extension WorkbenchViewModel {
    /// Selects a real inventory file in the same order as the document pop-up, wrapping at each end.
    func selectAdjacentDocument(offset: Int) {
        let ordered = DocumentNavigation.groups(documents).flatMap(\.documents)
        guard !ordered.isEmpty else { return }
        let current = ordered.firstIndex { $0.relativePath == selectedDocumentPath }
        let index = current.map { ($0 + offset % ordered.count + ordered.count) % ordered.count }
            ?? (offset < 0 ? ordered.count - 1 : 0)
        isChatVisible = false
        selectDocument(path: ordered[index].relativePath)
    }
}

/// Compact native View popover; zoom remains open while stepping, external actions use core validation.
struct ReaderViewMenu: View {
    @ObservedObject var model: WorkbenchViewModel
    @State private var isPresented = false

    var body: some View {
        Button { isPresented.toggle() } label: { Image(systemName: "ellipsis") }
            .help("View").accessibilityLabel("View").accessibilityIdentifier("reader-view-menu")
            .popover(isPresented: $isPresented, arrowEdge: .bottom) {
                VStack(alignment: .leading, spacing: 12) {
                    Picker("Presentation", selection: Binding(
                        get: { model.readerMode }, set: { model.setReaderMode($0) }
                    )) {
                        ForEach(ReaderMode.allCases) { Text($0.rawValue).tag($0) }
                    }
                    .pickerStyle(.segmented).frame(width: 160)
                    .disabled(model.documentSnapshot == nil || model.selectedDocument?.kind == .sourceText)
                    .accessibilityIdentifier("reader-mode")
                    Text("Zoom \(Double(model.readerZoom).formatted(.percent.precision(.fractionLength(0))))")
                        .font(.caption).foregroundStyle(.secondary)
                    ReaderZoomControls(model: model)
                    Divider()
                    if let specification = model.selectedSpecification, let document = model.selectedDocument {
                        let url = URL(fileURLWithPath: specification.path).appendingPathComponent(document.relativePath)
                        ExternalFileOpenButton(fileURL: url, model: model,
                            useDefaultApplication: document.kind == .unsupported, label: "Open in editor")
                        Button("Reveal in Finder", systemImage: "folder") {
                            Task {
                                do { try await model.revealSelectedDocument(fileURL: url) }
                                catch is CancellationError { }
                                catch { model.alert = WorkbenchAlert(title: "Cannot reveal document", error: error) }
                            }
                        }
                    }
                    Button(model.isOutlineVisible ? "Hide outline" : "Show outline", systemImage: "list.bullet.indent") {
                        model.isOutlineVisible.toggle()
                    }.disabled(model.documentSnapshot?.outline.isEmpty != false)
                }.padding(16)
            }
    }
}

/// Keeps skipped files visible without assigning them placeholder inventory entries.
struct DocumentInventoryWarnings: View {
    let warnings: [String]
    @State private var isPresented = false
    var body: some View {
        if !warnings.isEmpty {
            Button { isPresented.toggle() } label: { Image(systemName: "exclamationmark.triangle") }
                .help("Some files were not included")
                .accessibilityIdentifier("document-inventory-warnings")
                .popover(isPresented: $isPresented) {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Files not included").font(.headline)
                            ForEach(Array(warnings.enumerated()), id: \.offset) { _, warning in Text(warning) }
                        }.padding()
                    }.frame(width: 380, height: min(360, CGFloat(warnings.count * 60 + 60)))
                }
        }
    }
}
