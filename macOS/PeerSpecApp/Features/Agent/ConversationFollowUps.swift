import SwiftUI

extension FollowUpHoldReason {
    var explanation: String {
        switch self {
        case .turnStopped: "The turn was stopped. Send this follow-up when ready."
        case .turnFailed: "The turn failed. Send this follow-up when ready."
        case .questionPending: "The agent needs an answer before automatic delivery can continue."
        case .restarted: "The app restarted. Send this follow-up when ready."
        case .deliveryRefused: "Delivery was refused."
        }
    }
}

/// Owns the read-only list for one discussion. The core owns retention, append rules and delivery.
@MainActor
final class ConversationFollowUps: ObservableObject {
    private let workbench: Workbench
    private var conversationID: String?
    @Published private(set) var snapshot: FollowUpList?
    @Published private(set) var failure: String?
    @Published private(set) var isChanging = false
    private var operationTask: Task<Void, Never>?
    private lazy var refreshRead = CoalescedRefresh { [weak self] in await self?.read() }

    init(workbench: Workbench, changes: WorkbenchChanges) {
        self.workbench = workbench
        changes.observe(owner: self, ChangeHandlers(
            followUps: { [weak self] id in
                guard let self, id == conversationID else { return }
                refreshRead.request()
            },
            resync: { [weak self] in self?.refreshRead.request() }
        ))
    }

    func load(conversationID: String?) async {
        if self.conversationID != conversationID {
            self.conversationID = conversationID
            snapshot = nil
            failure = nil
        }
        guard conversationID != nil else { return }
        await refreshRead.refresh()
    }

    func refresh() async { await refreshRead.refresh() }
    func prepareToClose() async { await operationTask?.value }

    private func read() async {
        guard let id = conversationID else { return }
        do {
            let current = try await workbench.listFollowUps(conversationId: id)
            guard conversationID == id else { return }
            snapshot = current
            failure = nil
        } catch {
            guard conversationID == id else { return }
            failure = "Follow-ups could not be read: \(WorkbenchErrorPresentation.describe(error))"
        }
    }

    /// Sends exactly the displayed version. The core consumes it atomically, so a retry cannot post it twice.
    func sendNow(_ followUp: FollowUp, didDeliver: @escaping @MainActor (FollowUpDelivery) async -> Void) {
        guard !isChanging else { return }
        isChanging = true
        operationTask = Task {
            defer { isChanging = false; operationTask = nil }
            do {
                let delivered = try await workbench.sendFollowUpNow(followUpId: followUp.id, expectedVersion: followUp.version)
                await didDeliver(delivered)
                await refresh()
            } catch {
                let message = WorkbenchErrorPresentation.describe(error)
                await refresh()
                failure = "Follow-up delivery could not be confirmed: \(message) Check the discussion and retained follow-ups before trying again."
            }
        }
    }

    /// Removing a retained version never posts its text or changes the reply draft.
    func remove(_ followUp: FollowUp) {
        guard !isChanging else { return }
        isChanging = true
        operationTask = Task {
            defer { isChanging = false; operationTask = nil }
            do {
                try await workbench.removeFollowUp(followUpId: followUp.id, expectedVersion: followUp.version)
                await refresh()
            } catch {
                let message = WorkbenchErrorPresentation.describe(error)
                await refresh()
                failure = "Follow-up could not be removed: \(message)"
            }
        }
    }
}

/// The same retained messages appear above inline, docked and detached composers.
struct ConversationFollowUpList: View {
    @ObservedObject var session: ConversationSession
    @ObservedObject var followUps: ConversationFollowUps

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let snapshot = followUps.snapshot, !snapshot.followUps.isEmpty {
                ForEach(snapshot.followUps, id: \.id) { followUp in
                    VStack(alignment: .leading, spacing: 5) {
                        HStack {
                            Text("\(followUp.mode == .ask ? "Ask" : "Agent") · Follow-up \(followUp.position)")
                                .font(.caption.weight(.semibold))
                            if case .held = followUp.state { Text("Held").font(.caption).foregroundStyle(.orange) }
                            Spacer(minLength: 4)
                            Button("Edit") { session.editFollowUp(followUp) }
                                .accessibilityIdentifier("edit-follow-up-\(followUp.id)")
                            Button(session.agent.activeRun == nil ? "Send now" : "Steer now") {
                                followUps.sendNow(followUp) { await session.adoptFollowUpDelivery($0) }
                            }
                            .accessibilityIdentifier("send-follow-up-\(followUp.id)")
                            Button("Remove") { followUps.remove(followUp) }
                                .accessibilityIdentifier("remove-follow-up-\(followUp.id)")
                        }.buttonStyle(.borderless).controlSize(.small)
                        Text(followUp.body).font(.caption).lineLimit(3).textSelection(.enabled)
                        if case let .held(reason, detail) = followUp.state {
                            Text(detail ?? reason.explanation).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .padding(8)
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 6))
                }
            }
            if let failure = followUps.failure { InlineNotice(message: failure) }
        }
        .disabled(session.isClosing || session.isPosting || session.hasPendingMessageSubmission || followUps.isChanging)
        .accessibilityIdentifier("conversation-follow-ups")
        .task(id: session.saved.conversationId) { await followUps.load(conversationID: session.saved.conversationId) }
    }
}
