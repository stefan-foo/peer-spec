import SwiftUI

/// Hosts native row content inside AppKit without the label projection that hides outline controls.
struct CatalogTreeRow: View {
    @ObservedObject var model: WorkbenchViewModel
    let row: CatalogRow

    var body: some View {
        Group {
            switch row {
            case let .section(title):
                Text(title).font(.caption.bold()).foregroundStyle(.secondary)
            case let .project(project):
                HStack(spacing: 6) {
                    Label(project.label, systemImage: "folder").lineLimit(1)
                    Spacer(minLength: 4)
                    if project.trust == .untrusted {
                        Image(systemName: "shield.slash")
                            .foregroundStyle(.secondary)
                            .help("Untrusted project")
                            .accessibilityLabel("Untrusted project")
                            .accessibilityIdentifier("untrusted-project-\(project.id)")
                    }
                    if let recovery = model.recoveryBlockers {
                        RecoveryBlockerBadge(recovery: recovery, scope: .project(project.id))
                    }
                    ProjectWorktreeBadge(workspace: model.repositories, projectID: project.id)
                    if model.removingProjectIDs.contains(project.id) {
                        ProgressView().controlSize(.small).accessibilityLabel("Closing \(project.label)")
                    }
                    ProjectActionsMenu(model: model, project: project)
                }
                .contextMenu { ProjectRowActions(model: model, project: project) }
            case let .specification(specification):
                HStack(spacing: 6) {
                    SpecificationLabel(specification: specification)
                    Spacer(minLength: 4)
                    if let recovery = model.recoveryBlockers {
                        RecoveryBlockerBadge(recovery: recovery, scope: .specification(specification.id))
                    }
                    Menu {
                        Button("Rename…") { model.showRenameSpecification(specification) }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(.secondary)
                            .frame(width: 28, height: 24)
                            .contentShape(Rectangle())
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .frame(width: 28, height: 24)
                    .help("Actions for \(specification.title)")
                    .accessibilityLabel("Actions for \(specification.title)")
                    .accessibilityIdentifier("specification-actions-\(specification.id)")
                }
                .contextMenu {
                    Button("Rename…") { model.showRenameSpecification(specification) }
                }
            case let .document(_, document):
                DocumentTreeLabel(document: document)
            case let .showMore(projectID):
                Button("Show more") { model.showAllSpecificationProjectIDs.insert(projectID) }
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.accentColor)
                    .accessibilityIdentifier("show-more-specifications-\(projectID)")
            case let .showLess(projectID):
                Button("Show less") { model.showAllSpecificationProjectIDs.remove(projectID) }
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.accentColor)
                    .accessibilityIdentifier("show-less-specifications-\(projectID)")
            case let .notice(_, message):
                Label(message, systemImage: "info.circle")
                    .font(.caption).foregroundStyle(.secondary).lineLimit(1).help(message)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
    }
}

/// Presents one source inventory entry as a native sidebar row.
struct DocumentTreeLabel: View {
    let document: DocumentEntry

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 1) {
                Text(document.title)
                if document.title != document.relativePath {
                    Text(document.relativePath)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        } icon: {
            Image(systemName: icon)
                .foregroundStyle(.secondary)
        }
        .help("\(document.relativePath) · \(ByteCountFormatter.string(fromByteCount: Int64(document.size), countStyle: .file))")
    }

    private var icon: String {
        switch document.kind {
        case .markdown: "doc.richtext"
        case .image: "photo"
        case .unsupported: "questionmark.square.dashed"
        case .sourceText: "curlybraces"
        }
    }
}

/// Distinguishes available and retained-unavailable specification rows.
struct SpecificationLabel: View {
    let specification: SpecificationRow

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 1) {
                Text(specification.title)
                if !specification.relativePath.isEmpty {
                    Text(specification.relativePath)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        } icon: {
            Image(systemName: specification.available ? "doc.text" : "doc.badge.ellipsis")
                .foregroundStyle(specification.available ? .primary : .secondary)
        }
        .help(specification.available ? specification.path : "Unavailable: \(specification.path)")
        .accessibilityLabel(specification.available
                            ? specification.title
                            : "\(specification.title), unavailable")
    }
}
