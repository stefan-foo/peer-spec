import SwiftUI

/// How the saved presentation preference names each project order. The core defines the orders (`ProjectSortKey`);
/// the app stores them as these strings in `presentation.json` and names them in menus.
extension ProjectSortKey: CaseIterable, Identifiable {
    public static var allCases: [ProjectSortKey] { [.lastUpdate, .lastActivity, .manual] }
    public var id: Self { self }

    /// The saved name, or nil for a name this app does not know.
    init?(preference: String) {
        switch preference {
        case "last_update": self = .lastUpdate
        case "last_activity": self = .lastActivity
        case "manual": self = .manual
        default: return nil
        }
    }

    var preference: String {
        switch self {
        case .lastUpdate: "last_update"
        case .lastActivity: "last_activity"
        case .manual: "manual"
        }
    }

    var label: String {
        switch self {
        case .manual: "Manual order"
        case .lastUpdate: "Last update time"
        case .lastActivity: "Last activity"
        }
    }
}

/// How the saved presentation preference names each specification order; see `ProjectSortKey`.
extension SpecificationSortKey: CaseIterable, Identifiable {
    public static var allCases: [SpecificationSortKey] {
        [.lastUpdate, .lastActivity, .alphabeticalAscending, .alphabeticalDescending]
    }
    public var id: Self { self }

    /// The saved name, or nil for a name this app does not know.
    init?(preference: String) {
        switch preference {
        case "last_update": self = .lastUpdate
        case "last_activity": self = .lastActivity
        case "alphabetical_ascending": self = .alphabeticalAscending
        case "alphabetical_descending": self = .alphabeticalDescending
        default: return nil
        }
    }

    var preference: String {
        switch self {
        case .lastUpdate: "last_update"
        case .lastActivity: "last_activity"
        case .alphabeticalAscending: "alphabetical_ascending"
        case .alphabeticalDescending: "alphabetical_descending"
        }
    }

    var label: String {
        switch self {
        case .lastUpdate: "Last update time"
        case .lastActivity: "Last activity"
        case .alphabeticalAscending: "Alphabetical — ascending"
        case .alphabeticalDescending: "Alphabetical — descending"
        }
    }
}

/// Native pickers supply checkmarks for the selected durable order.
struct CatalogSortMenus: View {
    @ObservedObject var model: WorkbenchViewModel
    var body: some View {
        Menu("Sort projects") {
            Picker("Sort projects", selection: Binding(get: { model.projectSort }, set: { model.savePreferences(projectSort: $0) })) {
                ForEach(ProjectSortKey.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.inline)
        }
        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        Menu("Sort specifications") {
            Picker("Sort specifications", selection: Binding(get: { model.specificationSort }, set: { model.savePreferences(specificationSort: $0) })) {
                ForEach(SpecificationSortKey.allCases) { Text($0.label).tag($0) }
            }.pickerStyle(.inline)
        }
        .disabled(!model.preferencesLoaded || model.isSavingPreferences)
    }
}
