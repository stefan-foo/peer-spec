import AppKit
import SwiftUI

/// Startup screen shown instead of the workbench while the core refuses the data directory.
/// The core has opened nothing at this point: no recovery, scans, watchers or providers run, so every
/// action here is Retry, Start fresh or Quit. Presentation is keyed by the typed refusal, never by message text.
struct StoreRefusalView: View {
    @ObservedObject var model: WorkbenchViewModel
    let refusal: StoreRefusal
    @State private var isConfirmingFreshStart = false

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: symbol)
        } description: {
            VStack(spacing: 10) {
                Text(explanation)
                if let detail {
                    Text(detail)
                        .font(.callout.monospaced())
                        .textSelection(.enabled)
                        .multilineTextAlignment(.center)
                }
                if let failure = model.freshStartFailure {
                    InlineNotice(message: failure, title: "Start fresh failed")
                        .accessibilityIdentifier("fresh-start-failure")
                }
            }
            .frame(maxWidth: 520)
        } actions: {
            if canRetry {
                Button("Retry") { Task { await model.start() } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.isLoadingCatalog)
                    .accessibilityIdentifier("store-refusal-retry")
            }
            if case .needsFreshStart = refusal {
                Button("Start fresh…") { isConfirmingFreshStart = true }
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.isLoadingCatalog)
                    .accessibilityIdentifier("store-refusal-start-fresh")
            }
            Button("Quit Peer Spec") { NSApp.terminate(nil) }
                .accessibilityIdentifier("store-refusal-quit")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("store-refusal")
        .alert("Start fresh?", isPresented: $isConfirmingFreshStart) {
            Button("Cancel", role: .cancel) { }
            Button("Start fresh") { Task { await model.startFresh() } }
        } message: {
            Text("The existing data folder is renamed to a dated archive beside it, and Peer Spec creates a new data folder in its place. Nothing is deleted. Your specification files are not affected. Projects, discussions and settings kept in the archive do not appear in the new folder.")
        }
    }

    private var canRetry: Bool {
        switch refusal {
        case .inUse, .notWritable: true
        case .networkFilesystem, .cloudProviderRoot, .needsFreshStart, .notADataDirectory, .createdByNewerVersion,
             .sqliteMismatch: false
        }
    }

    private var symbol: String {
        switch refusal {
        case .inUse: "lock"
        case .needsFreshStart, .createdByNewerVersion: "externaldrive.badge.exclamationmark"
        case .notWritable, .networkFilesystem, .cloudProviderRoot, .notADataDirectory, .sqliteMismatch:
            "exclamationmark.triangle"
        }
    }

    private var title: String {
        switch refusal {
        case .inUse: "Data folder in use"
        case .notWritable: "Data folder not writable"
        case .networkFilesystem: "Data folder on a network share"
        case .cloudProviderRoot: "Data folder in a cloud-synced location"
        case .needsFreshStart: "Earlier data cannot be opened"
        case .notADataDirectory: "Folder is not a data folder"
        case .createdByNewerVersion: "Data created by a newer version"
        case .sqliteMismatch: "Unsupported SQLite library"
        }
    }

    private var explanation: String {
        switch refusal {
        case let .inUse(_, holder):
            "\(Self.holderDescription(holder)) is using this data folder. Only one application can use it at a time. Quit the other application, then retry."
        case .notWritable:
            "Peer Spec cannot write to this data folder and does not fall back to another one. Fix the folder's permissions, then retry."
        case .networkFilesystem:
            "This data folder is on a network share, where Peer Spec cannot rely on file locking. Use a folder on a local disk."
        case .cloudProviderRoot:
            "This data folder is inside an iCloud Drive or other cloud-storage folder, which can sync or evict its files while Peer Spec uses them. Use a folder outside it."
        case .needsFreshStart:
            "This data folder was created by an earlier version of Peer Spec and cannot be opened by this one. Start fresh keeps it as an archive beside the current folder and creates a new data folder."
        case .notADataDirectory:
            "This folder contains other files and no Peer Spec data, so Peer Spec will not use it. Choose an empty folder or an existing Peer Spec data folder. Its files were not changed."
        case .createdByNewerVersion:
            "This data folder was created by a newer version of Peer Spec. Open it with that version or a later one. Nothing in it has been changed."
        case .sqliteMismatch:
            "The SQLite library in this build differs from the reviewed one, so Peer Spec will not open its data with it."
        }
    }

    /// The path (with the reason when not writable) or SQLite difference the explanation refers to, shown selectable and unabbreviated.
    private var detail: String? {
        switch refusal {
        case let .notWritable(path, reason):
            "\(path)\n\(reason)"
        case let .inUse(path, _), let .networkFilesystem(path), let .cloudProviderRoot(path),
             let .needsFreshStart(path), let .notADataDirectory(path), let .createdByNewerVersion(path):
            path
        case let .sqliteMismatch(difference):
            difference
        }
    }

    private static func holderDescription(_ holder: DataDirectoryHolder?) -> String {
        guard let holder else { return "An unknown application" }
        var description = "\(holder.interface) (process \(holder.processId)"
        if let started = try? Date(holder.startedAt, strategy: .iso8601) {
            description += ", started \(started.formatted(date: .abbreviated, time: .shortened))"
        } else {
            description += ", started \(holder.startedAt)"
        }
        return description + ")"
    }
}
