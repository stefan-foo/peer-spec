import AppKit
import Foundation

/// Main-actor Quit/Restart gate confirms active work before stopping agents and flushing drafts.
/// A restart relaunches the same bundle/data directory only after this gate succeeds.
@MainActor
final class PeerSpecLifecycle: NSObject, NSApplicationDelegate {
    var model: WorkbenchViewModel?
    private var isTerminating = false
    private var didPrepareTermination = false
    private var isRestarting = false
    private let scheduleRelaunch: @MainActor (URL, URL) throws -> Void
    private let finishTermination: @MainActor () -> Void
    private let confirmStopAgents: @MainActor (Bool) -> Bool

    override convenience init() {
        self.init(scheduleRelaunch: ApplicationRestart.scheduleRelaunch,
                  finishTermination: { NSApp.terminate(nil) })
    }

    init(scheduleRelaunch: @escaping @MainActor (URL, URL) throws -> Void,
         finishTermination: @escaping @MainActor () -> Void,
         confirmStopAgents: (@MainActor (Bool) -> Bool)? = nil) {
        self.scheduleRelaunch = scheduleRelaunch
        self.finishTermination = finishTermination
        if let confirmStopAgents { self.confirmStopAgents = confirmStopAgents }
        else { self.confirmStopAgents = { Self.confirmActiveSessions(restarting: $0) } }
        super.init()
    }

    /// Cancelling this warning leaves provider cancellation and composer closure untouched.
    private static func confirmActiveSessions(restarting: Bool) -> Bool {
        let alert = NSAlert()
        alert.messageText = "Agent sessions are still working."
        alert.informativeText = restarting
            ? "Restarting stops the active sessions. Your discussions and saved work will remain available."
            : "Quitting stops the active sessions. Your discussions and saved work will remain available."
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Keep working")
        alert.addButton(withTitle: restarting ? "Stop sessions and restart" : "Stop sessions and quit")
        return alert.runModal() == .alertSecondButtonReturn
    }

    /// Flushes drafts and stops owned agents before scheduling relaunch; failure keeps the app open.
    func restartApplication() {
        guard !isTerminating else { return }
        isRestarting = true
        // Start the shared gate directly so retrying a failed restart does not depend on
        // AppKit's bookkeeping for an earlier cancelled termination request.
        if applicationShouldTerminate(NSApp) == .terminateNow { finishTermination() }
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if didPrepareTermination { return .terminateNow }
        guard model?.isSavingPreferences != true,
              model?.conversations?.agentSettings.isConfiguring != true,
              model?.conversations?.agentSettings.isSavingEditPreferences != true else {
            isRestarting = false
            return .terminateCancel
        }
        guard !isTerminating else { return .terminateCancel }
        guard let conversations = model?.conversations else { return .terminateNow }
        isTerminating = true
        Task {
            do {
                let activeAgents = try await model?.workbench?.hasActiveAgents() ?? false
                let admittingOrRefining = conversations.sessions.values.contains {
                    ($0.isPosting && $0.composerMode != .note) || $0.isAdmittingAgentAction
                        || $0.agent.isStarting || $0.draftRefinement.isRunning
                }
                if (activeAgents || admittingOrRefining) && !confirmStopAgents(isRestarting) {
                    isTerminating = false
                    isRestarting = false
                    return
                }
            } catch {
                isTerminating = false
                isRestarting = false
                model?.alert = WorkbenchAlert(title: "Unable to check active sessions", message: WorkbenchErrorPresentation.describe(error))
                return
            }
            do {
                try await model?.workbench?.stopAllAgents()
            } catch {
                let alert = NSAlert()
                alert.messageText = "Codex has not confirmed it stopped."
                alert.informativeText = WorkbenchErrorPresentation.describe(error)
                alert.addButton(withTitle: "Keep working")
                alert.runModal()
                isTerminating = false
                isRestarting = false
                return
            }
            let saved = await conversations.prepareToClose()
            // A submission admitted before closing may have finished setup while drafts flushed.
            // Reap that owned turn too before acknowledging application termination.
            do {
                try await model?.workbench?.stopAllAgents()
            } catch {
                conversations.cancelClose()
                isTerminating = false
                isRestarting = false
                model?.alert = WorkbenchAlert(title: "Codex has not stopped", message: WorkbenchErrorPresentation.describe(error))
                return
            }
            var shouldQuit = saved
            if !saved {
                let alert = NSAlert()
                alert.messageText = "Some draft text could not be saved."
                alert.informativeText = isRestarting ? "Keep Peer Spec open to retry saving before restarting." : "Keep Peer Spec open to retry saving. Quitting now discards unsaved changes."
                alert.addButton(withTitle: "Keep working")
                if !isRestarting { alert.addButton(withTitle: "Quit without saving") }
                shouldQuit = alert.runModal() == .alertSecondButtonReturn && !isRestarting
            }
            if shouldQuit && isRestarting {
                do {
                    guard let directory = model?.dataDirectoryURL else {
                        throw CocoaError(.fileNoSuchFile, userInfo: [NSLocalizedDescriptionKey: "The active data directory is unavailable."])
                    }
                    try scheduleRelaunch(Bundle.main.bundleURL, directory)
                } catch {
                    shouldQuit = false
                    model?.alert = WorkbenchAlert(title: "Unable to restart Peer Spec", message: WorkbenchErrorPresentation.describe(error))
                }
            }
            if !shouldQuit { conversations.cancelClose() }
            isTerminating = false
            isRestarting = false
            if shouldQuit {
                didPrepareTermination = true
                DispatchQueue.main.async { self.finishTermination() }
            }
        }
        // Return to the normal run loop while Swift tasks flush pending writes.
        // AppKit's terminate-later loop can stall the originating MainActor task.
        return .terminateCancel
    }
}
