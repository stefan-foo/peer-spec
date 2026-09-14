import AppKit
import SwiftUI

/// The personal appearance choice shared by the workbench and every native child window.
enum AppearancePreference: String, CaseIterable, Identifiable {
    case system
    case light
    case dark

    var id: Self { self }
    var label: String { rawValue.capitalized }

    /// Maps the persisted choice to AppKit; `nil` lets macOS select the system appearance.
    var nsAppearance: NSAppearance? {
        switch self {
        case .system: nil
        case .light: NSAppearance(named: .aqua)
        case .dark: NSAppearance(named: .darkAqua)
        }
    }

    var colorScheme: ColorScheme? {
        switch self {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}

/// Menu commands and settings share one app preference; AppKit propagates it to child windows.
struct AppearanceMenu: View {
    @AppStorage("appearance-preference") private var appearanceRawValue = AppearancePreference.system.rawValue

    var body: some View {
        Menu("Appearance") {
            Picker("Appearance", selection: Binding(
                get: { appearanceRawValue },
                set: { value in
                    appearanceRawValue = value
                    NSApp.appearance = AppearancePreference(rawValue: value)?.nsAppearance
                }
            )) {
                ForEach(AppearancePreference.allCases) { choice in
                    Text(choice.label).tag(choice.rawValue)
                }
            }
            .pickerStyle(.inline)
        }
    }
}

/// Native settings surface for the app-wide appearance preference.
struct AppearanceSettingsView: View {
    @Binding var preference: AppearancePreference

    var body: some View {
        Form {
            Picker("Appearance", selection: $preference) {
                ForEach(AppearancePreference.allCases) { choice in
                    Text(choice.label).tag(choice)
                }
            }
            .pickerStyle(.radioGroup)
            .accessibilityIdentifier("appearance-preference")
        }
        .padding(20)
        .frame(width: 360)
        .onChange(of: preference) { _, choice in NSApp.appearance = choice.nsAppearance }
    }
}
