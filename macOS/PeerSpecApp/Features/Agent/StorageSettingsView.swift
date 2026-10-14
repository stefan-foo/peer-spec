import Foundation
import SwiftUI

/// Main-actor presentation state for explicit Rust-owned inventory and cleanup requests.
@MainActor
final class StorageSettings: ObservableObject {
    @Published private(set) var usage: StorageUsage?
    @Published private(set) var isWorking = false
    @Published private(set) var failure: String?
    @Published private(set) var completion: String?
    /// The core operation behind `isWorking`, so Cancel can reach it; nil while nothing runs.
    @Published private(set) var operationID: String?
    private let workbench: Workbench

    init(workbench: Workbench) { self.workbench = workbench }

    var canClear: Bool {
        !isWorking && (usage?.reclaimableBytes ?? 0) > 0
    }

    func refresh() async {
        guard !isWorking else { return }
        isWorking = true
        failure = nil
        defer { isWorking = false }
        do {
            usage = try await measure()
        } catch {
            usage = nil
            // A cancelled measurement is not a failure; sizes simply stay unmeasured.
            if !WorkbenchErrorPresentation.isCancellation(error) { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }

    /// Runs only after the user confirms the visible loss of working copies and diagnostic logs.
    func clear() async {
        guard canClear else { return }
        isWorking = true
        failure = nil
        completion = nil
        defer { isWorking = false }
        do {
            let result = try await perform { id in try await workbench.clearTemporaryStorage(operationId: id) }
            usage = result.usage
            completion = "Cleared \(Self.format(result.removedBytes)) from \(result.removedItems) items."
        } catch {
            // Cancelling stops further removal; what was already removed stays removed, so say so and remeasure.
            if WorkbenchErrorPresentation.isCancellation(error) {
                completion = "Cleanup was cancelled. Files already removed stay removed."
            } else {
                failure = WorkbenchErrorPresentation.describe(error)
            }
            usage = nil
            do { usage = try await measure() }
            catch { failure = "\(failure ?? "Cleanup failed.") Storage refresh: \(WorkbenchErrorPresentation.describe(error))" }
        }
    }

    /// Cancels the running measurement or cleanup; it settles as cancelled, which is not shown as a failure.
    func cancel() {
        guard let operationID else { return }
        workbench.requestCancellation(of: operationID) { [weak self] error in
            self?.failure = WorkbenchErrorPresentation.describe(error)
        }
    }

    private func measure() async throws -> StorageUsage {
        try await perform { id in try await workbench.storageUsage(operationId: id) }
    }

    /// Runs one storage request under an operation identifier that `cancel` can reach.
    private func perform<Value>(_ request: @MainActor (String) async throws -> Value) async throws -> Value {
        let id = UUID().uuidString
        operationID = id
        defer { if operationID == id { operationID = nil } }
        return try await workbench.perform(operationID: id, request)
    }

    static func format(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
    }
}

/// Native storage settings explain retained history and the effect of explicitly clearing scratch.
struct StorageSettingsView: View {
    @StateObject private var storage: StorageSettings
    @State private var showsConfirmation = false

    init(workbench: Workbench) {
        _storage = StateObject(wrappedValue: StorageSettings(workbench: workbench))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 8) {
                Text("Local storage").font(.headline)
                InfoHelp("Storage cleanup help", details: "Sizes are summed file lengths in this app’s data directory; actual disk space recovered may differ because of filesystem sharing. Cleanup removes finished-run source copies, scratch files and debug logs, plus idle model/skill discovery and prompt-refinement files. Saved discussions, answers, drafts, proposals, source history, settings and Git worktrees are retained. Old capture copies and debug logs cannot be inspected afterward. Active runs and busy temporary files are skipped. Provider-owned history outside this data directory is not included.")
            }
            if let usage = storage.usage {
                HStack {
                    Text(StorageSettings.format(usage.totalBytes)).font(.title2.monospacedDigit())
                    Spacer()
                    Text("\(StorageSettings.format(usage.reclaimableBytes)) available to clear")
                        .foregroundStyle(.secondary)
                }
                .accessibilityIdentifier("storage-totals")
                Grid(alignment: .leading, horizontalSpacing: 18, verticalSpacing: 10) {
                    GridRow {
                        Text("Category").fontWeight(.medium)
                        Text("Size").fontWeight(.medium)
                        Text("Available to clear").fontWeight(.medium)
                    }
                    ForEach(Array(usage.rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            Text(title(row.category))
                            Text(StorageSettings.format(row.bytes)).monospacedDigit()
                            Text(row.removableItems > 0 ? StorageSettings.format(row.reclaimableBytes) : "Retained")
                                .foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                }
                .accessibilityIdentifier("storage-categories")
                if let runs = usage.rows.first(where: { $0.category == .agentRuns }), runs.retainedItems > 0 {
                    Text("\(runs.retainedItems) active or protected run folders retained.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                if usage.temporaryFilesBusy {
                    Text("Provider temporary files are in use. Refresh after discovery or refinement finishes.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            } else if storage.isWorking {
                ProgressView("Measuring storage…")
            }
            Divider()
            HStack {
                Button("Refresh") { Task { await storage.refresh() } }
                    .disabled(storage.isWorking)
                    .accessibilityIdentifier("refresh-storage")
                Spacer()
                if storage.isWorking {
                    ProgressView().controlSize(.small)
                    if storage.operationID != nil {
                        Button("Cancel") { storage.cancel() }
                            .help("Stop measuring or clearing")
                            .accessibilityIdentifier("cancel-storage-operation")
                    }
                }
                Button("Clear temporary files…") { showsConfirmation = true }
                    .disabled(!storage.canClear)
                    .accessibilityIdentifier("clear-temporary-storage")
            }
            Text("Specifications, discussions and saved history are kept.")
                .font(.caption).foregroundStyle(.secondary)
            if let completion = storage.completion {
                Label(completion, systemImage: "checkmark.circle")
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("storage-cleanup-completion")
            }
            if let failure = storage.failure {
                InlineNotice(message: failure)
                    .accessibilityIdentifier("storage-failure")
            }
        }
        .task { await storage.refresh() }
        .alert("Clear temporary files?", isPresented: $showsConfirmation) {
            Button("Cancel", role: .cancel) { }
            Button("Clear temporary files", role: .destructive) {
                Task { await storage.clear() }
            }
        } message: {
            Text("Remove finished-run working copies, scratch files and debug logs. Those files cannot be recovered. Specifications, discussions, answers, drafts, proposals and saved source history stay available. Active work is skipped.")
        }
    }

    private func title(_ category: StorageCategory) -> String {
        switch category {
        case .agentRuns: "Agent run files"
        case .agentWorkspaces: "Agent workspaces"
        case .temporaryFiles: "Provider temporary files"
        case .savedHistory: "Saved source and images"
        case .database: "Discussions and history"
        case .worktrees: "Git worktrees"
        case .other: "Settings and other files"
        }
    }
}
