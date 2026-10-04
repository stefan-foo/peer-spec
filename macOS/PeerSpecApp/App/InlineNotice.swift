import SwiftUI

/// Native, nonmodal feedback shared by forms, discussions, and source review.
/// Messages remain selectable and fully wrapped; severity is conveyed by an icon as well as color.
struct InlineNotice: View {
    /// Distinguishes failed actions from cautions and retained informational diagnostics.
    enum Severity {
        case error, warning, information

        var symbol: String {
            switch self {
            case .error: "exclamationmark.circle.fill"
            case .warning: "exclamationmark.triangle.fill"
            case .information: "info.circle.fill"
            }
        }

        var label: String {
            switch self {
            case .error: "Error"
            case .warning: "Warning"
            case .information: "Information"
            }
        }
    }

    let message: String
    var title: String? = nil
    var severity: Severity = .error
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.colorSchemeContrast) private var colorContrast

    private var accent: Color {
        switch severity {
        case .error:
            colorScheme == .dark
                ? Color(red: 0.88, green: 0.57, blue: 0.55)
                : Color(red: 0.62, green: 0.25, blue: 0.24)
        case .warning:
            colorScheme == .dark
                ? Color(red: 0.85, green: 0.69, blue: 0.43)
                : Color(red: 0.53, green: 0.37, blue: 0.16)
        case .information: Color.secondary
        }
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: severity.symbol)
                .foregroundStyle(accent)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
                if let title { Text(title).fontWeight(.semibold) }
                Text(message)
            }
            .foregroundStyle(.primary)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .font(.callout)
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 6))
        .overlay {
            RoundedRectangle(cornerRadius: 6)
                .strokeBorder(accent.opacity(colorContrast == .increased ? 0.65 : 0.24), lineWidth: 1)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(severity.label): \(title.map { "\($0). " } ?? "")\(message)")
    }
}

/// Keeps application failures visible without blocking navigation or requiring acknowledgement.
struct WorkbenchFailureBanner: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        if let alert = model.alert {
            HStack(alignment: .top, spacing: 8) {
                ScrollView {
                    InlineNotice(message: alert.message, title: alert.title)
                }
                .frame(maxHeight: 150)
                .fixedSize(horizontal: false, vertical: true)
                Button { model.alert = nil } label: {
                    Image(systemName: "xmark")
                }
                .buttonStyle(.borderless)
                .help("Dismiss error")
                .accessibilityLabel("Dismiss error")
                .accessibilityIdentifier("dismiss-workbench-error")
            }
            .padding(12)
            .background(Color(nsColor: .windowBackgroundColor))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("workbench-error-banner")
        }
    }
}
