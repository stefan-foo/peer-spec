import SwiftUI

/// Compact optional guidance shown on hover or activation, including keyboard and VoiceOver access.
struct InfoHelp: View {
    let title: String
    let details: String
    @State private var isPresented = false

    init(_ title: String, details: String) {
        self.title = title
        self.details = details
    }

    var body: some View {
        Button { isPresented.toggle() } label: {
            Image(systemName: "info.circle")
                .foregroundStyle(.secondary)
                .padding(2)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityHint(details)
        // Keep the popover open when the pointer moves into its selectable explanation.
        .onHover { if $0 { isPresented = true } }
        .popover(isPresented: $isPresented, arrowEdge: .bottom) {
            Text(details).font(.callout)
                .textSelection(.enabled)
                .frame(width: 280, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
                .padding(12)
        }
    }
}
