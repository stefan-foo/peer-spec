import SwiftUI

/// A confirmed agent result retained for the window lifetime; reading it does not accept a proposal.
struct AgentCompletionNotification: Identifiable {
    let id: String
    let draftID: String
    let specificationID: String
    let title: String
    let detail: String
}

/// App-wide completion inbox, observed independently of the currently selected specification.
struct AgentNotificationBell: View {
    @ObservedObject var workspace: ConversationWorkspace
    let open: @MainActor (AgentCompletionNotification) async -> Void
    @State private var isPresented = false

    var body: some View {
        Button { isPresented.toggle() } label: {
            HStack(spacing: 4) {
                Image(systemName: workspace.unreadNotificationCount == 0 ? "bell" : "bell.badge.fill")
                if workspace.unreadNotificationCount > 0 {
                    Text(String(workspace.unreadNotificationCount))
                        .font(.caption.bold())
                        .monospacedDigit()
                }
            }
        }
        .help("Agent notifications")
        .accessibilityLabel("Notifications, \(workspace.unreadNotificationCount) unread")
        .accessibilityIdentifier("agent-notifications")
        .popover(isPresented: $isPresented) {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Notifications").font(.headline)
                    Spacer()
                    Button("Clear All") { workspace.clearAllNotifications() }
                        .disabled(workspace.notifications.isEmpty)
                        .accessibilityIdentifier("clear-all-notifications")
                }
                if workspace.notifications.isEmpty {
                    ContentUnavailableView("No Notifications", systemImage: "bell", description:
                        Text("Completed agent answers and suggestions appear here."))
                } else {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 4) {
                            ForEach(workspace.notifications) { notification in
                                Button {
                                    isPresented = false
                                    Task { await open(notification) }
                                } label: {
                                    HStack(spacing: 10) {
                                        Image(systemName: "circle.fill")
                                            .foregroundStyle(Color.accentColor)
                                        VStack(alignment: .leading, spacing: 3) {
                                            Text(notification.detail).font(.callout.bold())
                                            Text(notification.title).font(.callout).lineLimit(2)
                                        }
                                        Spacer()
                                        Image(systemName: "chevron.right").foregroundStyle(.secondary)
                                    }
                                    .padding(10)
                                    .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("notification-\(notification.id)")
                            }
                        }
                    }
                }
            }
            .padding()
            .frame(width: 360, height: 360, alignment: .topLeading)
        }
    }
}
