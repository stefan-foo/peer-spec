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
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        Menu("Appearance") {
            Picker("Appearance", selection: Binding(
                get: { model.appearancePreference },
                set: { value in
                    model.savePreferences(appearance: value)
                }
            )) {
                ForEach(AppearancePreference.allCases) { choice in
                    Text(choice.label).tag(choice)
                }
            }
            .pickerStyle(.inline)
            .disabled(!model.preferencesLoaded || model.isSavingPreferences)
        }
    }
}

/// Native appearance choices with decorative previews; selection uses the shared persisted binding.
struct AppearanceSettingsView: View {
    @Binding var preference: AppearancePreference

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            Text("Choose how Peer Spec looks.")
                .foregroundStyle(.secondary)
            HStack(alignment: .top, spacing: 16) {
                ForEach(AppearancePreference.allCases) { choice in
                    Button { preference = choice } label: {
                        VStack(spacing: 10) {
                            AppearancePreview(choice: choice)
                                .frame(height: 88)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .padding(4)
                                .overlay {
                                    RoundedRectangle(cornerRadius: 12)
                                        .strokeBorder(preference == choice ? Color.accentColor : Color.secondary.opacity(0.25),
                                                      lineWidth: preference == choice ? 2 : 1)
                                }
                            HStack(spacing: 5) {
                                Image(systemName: preference == choice ? "checkmark.circle.fill" : "circle")
                                    .foregroundStyle(preference == choice ? Color.accentColor : Color.secondary)
                                Text(choice.label)
                                    .foregroundStyle(.primary)
                            }
                            .font(.callout)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .frame(maxWidth: .infinity)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(choice.label)
                    .accessibilityValue(preference == choice ? "Selected" : "Not selected")
                    .accessibilityAddTraits(preference == choice ? [.isButton, .isSelected] : [.isButton])
                    .accessibilityIdentifier("appearance-" + choice.rawValue)
                }
            }
            Divider()
            Label("System follows your Mac’s appearance automatically.", systemImage: "desktopcomputer")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: preference) { _, choice in NSApp.appearance = choice.nsAppearance }
    }
}

/// A small workbench illustration; explicit colors depict each choice independently of the active theme.
private struct AppearancePreview: View {
    let choice: AppearancePreference

    var body: some View {
        GeometryReader { geometry in
            ZStack {
                window(isDark: choice == .dark)
                if choice == .system {
                    window(isDark: true)
                        .mask(alignment: .trailing) {
                            Rectangle().frame(width: geometry.size.width / 2)
                        }
                }
            }
        }
        .accessibilityHidden(true)
    }

    private func window(isDark: Bool) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 3) {
                ForEach(0..<3) { _ in
                    Circle().fill(isDark ? Color.white.opacity(0.35) : Color.black.opacity(0.2))
                        .frame(width: 4, height: 4)
                }
                Spacer()
            }
            .padding(7)
            .background(isDark ? Color(white: 0.22) : Color(white: 0.89))
            HStack(spacing: 0) {
                VStack(spacing: 6) {
                    RoundedRectangle(cornerRadius: 2).fill(Color.accentColor.opacity(0.65)).frame(height: 5)
                    RoundedRectangle(cornerRadius: 2).fill(Color(white: isDark ? 0.32 : 0.78)).frame(height: 4)
                    RoundedRectangle(cornerRadius: 2).fill(Color(white: isDark ? 0.32 : 0.78)).frame(height: 4)
                    Spacer(minLength: 0)
                }
                .padding(7)
                .frame(width: 35)
                .background(isDark ? Color(white: 0.16) : Color(white: 0.94))
                VStack(alignment: .leading, spacing: 6) {
                    RoundedRectangle(cornerRadius: 2).fill(isDark ? Color(white: 0.8) : Color(white: 0.3))
                        .frame(width: 36, height: 5)
                    RoundedRectangle(cornerRadius: 2).fill(Color(white: isDark ? 0.32 : 0.78)).frame(height: 3)
                    RoundedRectangle(cornerRadius: 2).fill(Color(white: isDark ? 0.32 : 0.78)).frame(height: 3)
                    Spacer(minLength: 0)
                }
                .padding(9)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(isDark ? Color(white: 0.11) : Color.white)
            }
        }
    }
}
