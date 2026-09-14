import SwiftUI

/// Presents the transient native catalog search controls and moves focus without changing workbench selection.
struct CatalogSearch: View {
    @ObservedObject var model: WorkbenchViewModel
    @FocusState private var isSearchFocused: Bool

    var body: some View {
        Group {
            if model.isCatalogSearchVisible {
                HStack(spacing: 8) {
                    TextField("Search projects and specifications", text: Binding(
                        get: { model.query },
                        set: { model.setSearchQuery($0) }
                    ))
                    .textFieldStyle(.roundedBorder)
                    .focused($isSearchFocused)
                    .onAppear { isSearchFocused = true }
                    .accessibilityIdentifier("catalog-search")

                    Button(action: model.dismissCatalogSearch) {
                        Image(systemName: "xmark.circle.fill")
                    }
                    .buttonStyle(.borderless)
                    .help("Clear and close search")
                    .accessibilityLabel("Clear and close search")
                    .accessibilityIdentifier("clear-catalog-search")
                }
                .padding(.horizontal)
                .padding(.vertical, 8)
            }
        }
        .onChange(of: model.catalogSearchActivationID) { _, _ in
            isSearchFocused = true
        }
        .onExitCommand {
            guard model.isCatalogSearchVisible else { return }
            model.dismissCatalogSearch()
        }
    }
}

/// Compact magnifier used beside the Projects sidebar heading.
struct CatalogSearchButton: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        Button(action: model.activateCatalogSearch) {
            Image(systemName: "magnifyingglass")
        }
        .buttonStyle(.borderless)
        .help("Search projects and specifications")
        .accessibilityLabel("Search projects and specifications")
        .accessibilityHint("Reveals and focuses catalog search")
        .accessibilityIdentifier("activate-catalog-search")
        .frame(width: 24, height: 24)
    }
}
