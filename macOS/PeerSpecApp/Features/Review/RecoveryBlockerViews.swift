import SwiftUI

/// The blockers of one scope, shown as persistent notices with the actions the core offers. Nothing here is a
/// modal alert: a blocker stays on its specification, project or discussion until the core settles it, and each
/// action asks for its own confirmation first.
struct RecoveryBlockerList: View {
    @ObservedObject var recovery: RecoveryBlockers
    let scope: RecoveryBlockerScope
    /// Opens Activity for blockers whose remedy lives there; nil hides that button.
    var showActivity: (() -> Void)?
    /// Space around the list, added only while a blocker is shown so an empty list takes no room.
    var padding: CGFloat = 8
    /// Fill behind the list, for placement over the reader.
    var usesBarBackground = false

    var body: some View {
        let blockers = recovery.blockers(in: scope)
        if !blockers.isEmpty {
            VStack(spacing: 8) {
                ForEach(blockers, id: \.identity) { blocker in
                    RecoveryBlockerView(recovery: recovery, blocker: blocker, showActivity: showActivity)
                }
            }
            .padding(padding)
            .background(usesBarBackground ? AnyShapeStyle(Material.bar) : AnyShapeStyle(Color.clear))
        }
    }
}

/// One blocker: what happened, what each offered action does, and the buttons for exactly those actions.
struct RecoveryBlockerView: View {
    @ObservedObject var recovery: RecoveryBlockers
    let blocker: RecoveryBlocker
    var showActivity: (() -> Void)?
    @State private var confirming: RecoveryAction?

    private var isResolving: Bool {
        blocker.operationID.map { recovery.resolving.contains($0) } ?? false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            InlineNotice(message: blocker.message, title: blocker.title, severity: .warning)
            if let operationID = blocker.operationID, let failure = recovery.actionFailures[operationID] {
                InlineNotice(message: failure, title: "The action did not finish", severity: .error)
            }
            if !blocker.actions.isEmpty || (blocker.pointsToActivity && showActivity != nil) {
                HStack(spacing: 8) {
                    ForEach(blocker.actions, id: \.self) { action in
                        Button(action.label) { confirming = action }
                            .disabled(isResolving)
                            .accessibilityIdentifier("recovery-\(action.identifier)-\(blocker.identity)")
                    }
                    if blocker.pointsToActivity, let showActivity {
                        Button("Show activity", action: showActivity)
                            .accessibilityIdentifier("recovery-show-activity-\(blocker.identity)")
                    }
                    if isResolving { ProgressView().controlSize(.small) }
                    Spacer(minLength: 0)
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("recovery-blocker-\(blocker.identity)")
        .confirmationDialog(
            confirming.map { blocker.confirmationTitle(for: $0) } ?? "",
            isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }),
            titleVisibility: .visible
        ) {
            if let action = confirming {
                Button(action.label, role: action.isDestructive ? .destructive : nil) {
                    Task { await recovery.resolve(blocker, action: action) }
                }
                Button("Cancel", role: .cancel) {}
            }
        } message: {
            if let action = confirming { Text(blocker.confirmation(for: action)) }
        }
    }
}

/// A caution symbol for a catalog row whose specification or project has a blocker.
struct RecoveryBlockerBadge: View {
    @ObservedObject var recovery: RecoveryBlockers
    let scope: RecoveryBlockerScope

    var body: some View {
        if !recovery.blockers(in: scope).isEmpty {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
                .help("Needs recovery. Select it to review the options.")
                .accessibilityLabel("Needs recovery")
                .accessibilityIdentifier("recovery-blocker-badge")
        }
    }
}

/// The project overview's section for a failed specification creation.
struct ProjectRecoverySection: View {
    @ObservedObject var recovery: RecoveryBlockers
    let projectID: String

    var body: some View {
        if !recovery.blockers(in: .project(projectID)).isEmpty {
            Section("Needs recovery") {
                RecoveryBlockerList(recovery: recovery, scope: .project(projectID), padding: 0)
            }
        }
    }
}
