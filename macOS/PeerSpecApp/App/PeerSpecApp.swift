import SwiftUI

/// Native macOS entry point for the local Peer Spec workbench.
@main
struct PeerSpecApp: App {
    @StateObject private var model = WorkbenchViewModel()
    @NSApplicationDelegateAdaptor(PeerSpecLifecycle.self) private var lifecycle
    private var appearance: AppearancePreference { model.appearancePreference }

    var body: some Scene {
        Window("Peer Spec", id: "workbench") {
            WorkbenchWindow(model: model)
                .onAppear {
                    lifecycle.model = model
                    NSApp.appearance = appearance.nsAppearance
                }
                .preferredColorScheme(appearance.colorScheme)
                .onChange(of: model.appearancePreference) { _, _ in NSApp.appearance = appearance.nsAppearance }
        }
        .defaultSize(width: 1280, height: 820)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands { PeerSpecCommands() }
        Settings {
            AppSettingsView(model: model)
        }
    }
}

/// Presents the application-owned model so pending draft writes survive window teardown.
private struct WorkbenchWindow: View {
    @ObservedObject var model: WorkbenchViewModel

    var body: some View {
        WorkbenchView(model: model)
            .frame(minWidth: 900, minHeight: 600)
            .focusedSceneObject(model)
            .touchBar { ReaderZoomControls(model: model) }
            .task {
                await model.start()
                await NativeValidationCapture.captureIfRequested(
                    model: model,
                    arguments: CommandLine.arguments
                )
            }
    }
}
