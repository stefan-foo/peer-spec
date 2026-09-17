import SwiftUI

/// Saved project presentation order; source directories are never moved.
enum ProjectSort: String, CaseIterable, Identifiable {
    case lastUpdate = "last_update"
    case lastActivity = "last_activity"
    case manual
    var id: Self { self }
    var label: String { switch self { case .manual: "Manual order"; case .lastUpdate: "Last update time"; case .lastActivity: "Last activity" } }
}

/// Saved specification presentation order, with deterministic ties and unknown dates last.
enum SpecificationSort: String, CaseIterable, Identifiable {
    case lastUpdate = "last_update"
    case lastActivity = "last_activity"
    case alphabeticalAscending = "alphabetical_ascending"
    case alphabeticalDescending = "alphabetical_descending"
    var id: Self { self }
}

extension CatalogSnapshot {
    /// Sorts cached metadata once per catalog or preference change, never during row rendering.
    func ordered(projects projectSort: ProjectSort, specifications specificationSort: SpecificationSort,
                 manualOrder: [String]) -> Self {
        let ranks = Dictionary(uniqueKeysWithValues: manualOrder.enumerated().map { ($0.element, $0.offset) })
        let originalRanks = Dictionary(uniqueKeysWithValues: projects.enumerated().map { ($0.element.id, $0.offset) })
        func sortedSpecs(_ rows: [SpecificationRow]) -> [SpecificationRow] {
            rows.sorted { left, right in
                if specificationSort == .lastUpdate, left.modifiedAt != right.modifiedAt {
                    return (left.modifiedAt ?? .min) > (right.modifiedAt ?? .min)
                }
                if specificationSort == .lastActivity, left.lastActivityAt != right.lastActivityAt {
                    return (left.lastActivityAt ?? "") > (right.lastActivityAt ?? "")
                }
                let nameOrder = left.title.localizedStandardCompare(right.title)
                if nameOrder != .orderedSame {
                    return specificationSort == .alphabeticalDescending
                        ? nameOrder == .orderedDescending : nameOrder == .orderedAscending
                }
                return (left.relativePath, left.id) < (right.relativePath, right.id)
            }
        }
        var result = self
        // Compute maxima before sorting, so comparisons do not repeatedly scan each project's specs.
        let updates = Dictionary(uniqueKeysWithValues: projects.map {
            ($0.id, $0.specifications.filter(\.available).compactMap(\.modifiedAt).max() ?? Int64.min)
        })
        let activity = Dictionary(uniqueKeysWithValues: projects.map {
            ($0.id, $0.specifications.filter(\.available).compactMap(\.lastActivityAt).max() ?? "")
        })
        result.projects.sort { left, right in
            if projectSort == .lastUpdate, updates[left.id] != updates[right.id] {
                return (updates[left.id] ?? .min) > (updates[right.id] ?? .min)
            }
            if projectSort == .lastActivity, activity[left.id] != activity[right.id] {
                return (activity[left.id] ?? "") > (activity[right.id] ?? "")
            }
            let leftRank = ranks[left.id] ?? (manualOrder.count + (originalRanks[left.id] ?? 0))
            let rightRank = ranks[right.id] ?? (manualOrder.count + (originalRanks[right.id] ?? 0))
            return leftRank < rightRank
        }
        for index in result.projects.indices {
            result.projects[index].specifications = sortedSpecs(result.projects[index].specifications)
        }
        result.standaloneSpecs = sortedSpecs(result.standaloneSpecs)
        return result
    }
}

/// Native pickers supply checkmarks for the selected durable order.
struct CatalogSortMenus: View {
    @ObservedObject var model: WorkbenchViewModel
    var body: some View {
        Menu("Sort projects") {
            Picker("Sort projects", selection: Binding(get: { model.projectSort }, set: { model.savePreferences(projectSort: $0) })) {
                ForEach(ProjectSort.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.inline)
        }
        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        Menu("Sort specifications") {
            Picker("Sort specifications", selection: Binding(get: { model.specificationSort }, set: { model.savePreferences(specificationSort: $0) })) {
                Text("Last update time").tag(SpecificationSort.lastUpdate)
                Text("Last activity").tag(SpecificationSort.lastActivity)
                Text("Alphabetical — ascending").tag(SpecificationSort.alphabeticalAscending)
                Text("Alphabetical — descending").tag(SpecificationSort.alphabeticalDescending)
            }.pickerStyle(.inline)
        }
        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
    }
}
