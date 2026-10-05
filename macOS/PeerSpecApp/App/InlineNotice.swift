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

extension InlineNotice.Severity {
    /// Maps the severity the presenter chose for a core `code` to notice styling.
    init(_ severity: WorkbenchErrorPresentation.Severity) {
        switch severity {
        case .error: self = .error
        case .warning: self = .warning
        case .information: self = .information
        }
    }
}

/// Keeps application failures visible without blocking navigation or requiring acknowledgement.
struct WorkbenchFailureBanner: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        if let alert = model.alert {
            HStack(alignment: .top, spacing: 8) {
                ScrollView {
                    InlineNotice(message: alert.message, title: alert.title,
                                 severity: InlineNotice.Severity(alert.severity))
                }
                .frame(maxHeight: 150)
                .fixedSize(horizontal: false, vertical: true)
                Button { model.alert = nil } label: {
                    Image(systemName: "xmark")
                }
                .buttonStyle(.borderless)
                .help("Dismiss")
                .accessibilityLabel("Dismiss")
                .accessibilityIdentifier("dismiss-workbench-error")
            }
            .padding(12)
            .background(Color(nsColor: .windowBackgroundColor))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("workbench-error-banner")
        }
    }
}

/// Names the archive Start fresh left beside the new data directory until the user dismisses it,
/// so they can delete it when they no longer need it. The app never deletes it.
struct FreshStartArchiveBanner: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        if let archive = model.freshStartArchive {
            HStack(alignment: .top, spacing: 8) {
                InlineNotice(
                    message: "Your earlier data folder was kept at \(archive). Delete it when you no longer need it.",
                    title: "Peer Spec started with a new data folder",
                    severity: .information
                )
                Button { model.dismissFreshStartArchive() } label: {
                    Image(systemName: "xmark")
                }
                .buttonStyle(.borderless)
                .help("Dismiss notice")
                .accessibilityLabel("Dismiss notice")
                .accessibilityIdentifier("dismiss-fresh-start-notice")
            }
            .padding(12)
            .background(Color(nsColor: .windowBackgroundColor))
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("fresh-start-notice")
        }
    }
}
