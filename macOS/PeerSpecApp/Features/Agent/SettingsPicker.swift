import SwiftUI

/// Keeps settings labels flush left and native menus in a compact trailing column.
/// Labels use the remaining space and wrap; optional help retains its own column.
struct SettingsPicker<Selection: Hashable, Options: View>: View {
    let title: String
    @Binding var selection: Selection
    var helpTitle: String? = nil
    var helpDetails: String? = nil
    @ViewBuilder var options: () -> Options

    init(_ title: String, selection: Binding<Selection>, helpTitle: String? = nil,
         helpDetails: String? = nil, @ViewBuilder options: @escaping () -> Options) {
        self.title = title
        _selection = selection
        self.helpTitle = helpTitle
        self.helpDetails = helpDetails
        self.options = options
    }

    var body: some View {
        HStack(alignment: .center, spacing: 10) {
            Text(title)
                .fixedSize(horizontal: false, vertical: true)
                .multilineTextAlignment(.leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityHidden(true)
            Picker("", selection: $selection, content: options)
                .labelsHidden()
                .accessibilityLabel(title)
                .pickerStyle(.menu)
                .controlSize(.regular)
                .frame(width: 250)
            Group {
                if let helpTitle, let helpDetails {
                    InfoHelp(helpTitle, details: helpDetails)
                } else {
                    Color.clear.accessibilityHidden(true)
                }
            }
            .frame(width: 20, height: 20)
        }
        .frame(maxWidth: .infinity, minHeight: 26)
    }
}
