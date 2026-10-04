import SwiftUI

/// A compact one-based position from the shared, Rust-owned waiting queue; display performs no reads.
struct QueuedSessionBadge: View {
    let position: UInt64

    var body: some View {
        Text("\(position)")
            .font(.caption2.monospacedDigit().weight(.medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 5)
            .frame(minWidth: 18, minHeight: 18)
            .background(Color.secondary.opacity(0.14), in: Capsule())
            .fixedSize()
            .help("Queued, position \(position)")
            .accessibilityLabel("Queued, position \(position)")
    }
}
