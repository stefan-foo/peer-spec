import AppKit
import SwiftUI

/// Native search and grouped results inside the transient palette panel. No work starts on appearance.
struct CommandPaletteView: View {
    @ObservedObject var palette: CommandPalette

    var body: some View {
        VStack(spacing: 0) {
            PaletteSearchField(palette: palette)
                .frame(height: 30).padding(16)
            Divider()
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 14) {
                        if palette.results.isEmpty {
                            Text("No results").foregroundStyle(.secondary).padding(12)
                        }
                        ForEach(palette.sections) { section in
                            VStack(alignment: .leading, spacing: 4) {
                                Text(section.group.heading).font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary).padding(.horizontal, 10)
                                ForEach(section.entries) { entry in
                                    Button { palette.choose(entry) } label: {
                                        HStack(spacing: 10) {
                                            Image(systemName: icon(entry.group)).foregroundStyle(.secondary)
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(entry.label).lineLimit(1)
                                                if let detail = entry.detail {
                                                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                                }
                                            }
                                            Spacer(minLength: 4)
                                            if let shortcut = entry.shortcut {
                                                Text(shortcut).font(.caption.monospaced()).foregroundStyle(.secondary)
                                            }
                                        }
                                        .padding(.horizontal, 10).padding(.vertical, 8)
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                        .contentShape(Rectangle())
                                    }
                                    .buttonStyle(.plain)
                                    .background(palette.selectedID == entry.id ? Color.accentColor.opacity(0.16) : .clear,
                                                in: RoundedRectangle(cornerRadius: 6))
                                    .accessibilityAddTraits(palette.selectedID == entry.id ? [.isSelected] : [])
                                    .accessibilityIdentifier("palette-result-\(entry.id)")
                                    .id(entry.id)
                                }
                            }
                        }
                    }.padding(10)
                }
                .onChange(of: palette.selectedID) { _, id in
                    if let id { proxy.scrollTo(id, anchor: .center) }
                }
            }
            Divider()
            HStack {
                Text("\(palette.results.count) results").accessibilityIdentifier("palette-result-count")
                Spacer()
                Text("↑ ↓ Select   Return Open   Esc Close")
            }.font(.caption).foregroundStyle(.secondary).padding(10)
        }
        .accessibilityIdentifier("command-palette")
    }

    private func icon(_ group: PaletteGroup) -> String {
        switch group {
        case .commands: "command"
        case .specifications: "doc.text"
        case .discussions: "bubble.left.and.bubble.right"
        }
    }
}

/// Keeps platform text editing, selection and accessibility while the panel handles result navigation.
private struct PaletteSearchField: NSViewRepresentable {
    @ObservedObject var palette: CommandPalette

    func makeCoordinator() -> Coordinator { Coordinator(palette: palette) }

    func makeNSView(context: Context) -> NSSearchField {
        let field = PaletteNativeSearchField()
        field.placeholderString = "Search commands, specifications and discussions"
        field.delegate = context.coordinator
        field.sendsSearchStringImmediately = true
        field.setAccessibilityLabel("Search commands, specifications and discussions")
        field.setAccessibilityIdentifier("command-palette-search")
        return field
    }

    func updateNSView(_ field: NSSearchField, context: Context) {
        if field.stringValue != palette.query { field.stringValue = palette.query }
    }

    /// Sends native text changes to the pure ranking model; the search field owns text-editing state.
    final class Coordinator: NSObject, NSSearchFieldDelegate {
        let palette: CommandPalette
        init(palette: CommandPalette) { self.palette = palette }
        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSSearchField else { return }
            palette.query = field.stringValue
        }
    }
}

/// Installs initial text focus when SwiftUI attaches the field, including after the panel becomes key.
private final class PaletteNativeSearchField: NSSearchField {
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard let window else { return }
        window.initialFirstResponder = self
        if window.isKeyWindow { window.makeFirstResponder(self) }
    }
}
