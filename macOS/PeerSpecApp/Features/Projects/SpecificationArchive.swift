import SwiftUI

/// Presents retained local records separately from the current filesystem catalog.
/// It never restores files or joins histories merely because their paths match.
struct SpecificationArchive: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Specification Archive").font(.title2)
                Spacer()
                Button("Done") { model.isShowingArchive = false }
                    .keyboardShortcut(.cancelAction)
            }
            Text("These specifications are no longer available at their recorded folders. Saved discussions and captured history remain on this Mac. Source files are not restored automatically.")
                .foregroundStyle(.secondary)
            if model.archivedSpecifications.isEmpty {
                ContentUnavailableView("No Archived Specifications", systemImage: "archivebox")
            } else {
                List(model.archivedSpecifications, id: \.id) { specification in
                    Button {
                        model.select(.specification(specification.id))
                        model.isShowingArchive = false
                    } label: {
                        HStack {
                            Image(systemName: "archivebox")
                            VStack(alignment: .leading, spacing: 4) {
                                Text(specification.title).foregroundStyle(.primary)
                                Text(specification.path).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Image(systemName: "chevron.right").foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 4)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help("Open retained history for \(specification.title)")
                }
            }
        }
        .padding(20)
        .frame(minWidth: 580, idealWidth: 680, minHeight: 360)
        .accessibilityIdentifier("specification-archive")
    }
}

extension CatalogSnapshot {
    /// The main tree shows current source only; the complete snapshot remains available for history and selection.
    var currentSpecifications: CatalogSnapshot {
        var snapshot = self
        snapshot.projects = projects.map { project in
            var current = project
            current.specifications = project.specifications.filter(\.available)
            return current
        }
        snapshot.standaloneSpecs = standaloneSpecs.filter(\.available)
        return snapshot
    }
}

extension WorkbenchViewModel {
    var archivedSpecifications: [SpecificationRow] {
        guard let catalog else { return [] }
        return (catalog.projects.flatMap(\.specifications) + catalog.standaloneSpecs)
            .filter { !$0.available }
    }
}
