import SwiftUI

/// Native magnification actions shared by the reader toolbar and an available Touch Bar.
struct ReaderZoomControls: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        ControlGroup {
            Button {
                model.setReaderZoom(model.readerZoom / 1.2)
            } label: {
                Label("Zoom Out", systemImage: "minus.magnifyingglass")
            }
            .help("Zoom Out (⌘−)")
            .disabled(model.readerZoom <= 0.5)
            Button {
                model.setReaderZoom(1)
            } label: {
                Text(Double(model.readerZoom), format: .percent.precision(.fractionLength(0)))
                    .monospacedDigit()
            }
            .help("Actual Size (⌘0)")
            .accessibilityLabel("Actual Size")
            .accessibilityValue(Double(model.readerZoom).formatted(.percent.precision(.fractionLength(0))))
            Button {
                model.setReaderZoom(model.readerZoom * 1.2)
            } label: {
                Label("Zoom In", systemImage: "plus.magnifyingglass")
            }
            .help("Zoom In (⌘+)")
            .disabled(model.readerZoom >= 4)
        }
        .labelStyle(.iconOnly)
        .disabled(model.selectedDocumentPath == nil)
        .accessibilityIdentifier("reader-zoom")
    }
}
