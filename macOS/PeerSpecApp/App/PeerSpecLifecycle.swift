import AppKit
import Foundation

/// What the Quit or Restart warning tells the person, derived from the core's shutdown preparation only: the
/// native layer keeps no flags of its own about work in flight.
struct QuitWarning: Equatable {
    /// Running turns or editing jobs exist, so confirming stops Codex sessions and retains queued work.
    let stopsAgents: Bool
    /// One line per kind of work that quitting stops, retains or interrupts.
    let lines: [String]

    init(_ preparation: ShutdownPreparation) {
        stopsAgents = preparation.requiresAgentStop
        var lines: [String] = []
        func count(_ number: Int, _ singular: String, _ plural: String) -> String {
            number == 1 ? "1 \(singular)" : "\(number) \(plural)"
        }
        if !preparation.runningTurns.isEmpty {
            lines.append("\(count(preparation.runningTurns.count, "Codex turn", "Codex turns")) will be stopped.")
        }
        let runningJobs = preparation.editingQueues.reduce(0) { $0 + $1.runningJobIds.count }
        if runningJobs > 0 {
            lines.append("\(count(runningJobs, "running editing request", "running editing requests")) will be stopped.")
        }
        let queuedJobs = preparation.editingQueues.reduce(0) { $0 + $1.queuedJobIds.count }
        if queuedJobs > 0 {
            lines.append("\(count(queuedJobs, "queued editing request", "queued editing requests")) will be kept. Eligible work continues when you reopen the app.")
        }
        if !preparation.gitCheckouts.isEmpty {
            lines.append("\(count(preparation.gitCheckouts.count, "Git operation", "Git operations")) will be interrupted.")
        }
        if !preparation.sourceOperations.isEmpty {
            lines.append("\(count(preparation.sourceOperations.count, "source change", "source changes")) being applied will be interrupted and need recovery.")
        }
        if !preparation.submissionsInFlight.isEmpty {
            lines.append("\(count(preparation.submissionsInFlight.count, "message", "messages")) still being sent will be interrupted.")
        }
        if preparation.refinementsInFlight > 0 {
            lines.append("A prompt refinement will be cancelled.")
        }
        if !preparation.operations.isEmpty {
            lines.append("\(count(preparation.operations.count, "background operation", "background operations")) will be cancelled.")
        }
        if !preparation.unsavedDrafts.isEmpty {
            lines.append("\(count(preparation.unsavedDrafts.count, "draft", "drafts")) held only in memory will be saved if they contain text.")
        }
        self.lines = lines
    }
}

/// Wakes one waiter when a run notice arrives. A notice that arrives before the wait starts is not lost.
@MainActor
private final class RunNoticeSignal {
    private var waiter: CheckedContinuation<Void, Never>?
    private var isRaised = false

    func raise() {
        if let waiter {
            self.waiter = nil
            waiter.resume()
        } else {
            isRaised = true
        }
    }

    /// Returns after the next `raise()` or at `deadline`, whichever comes first.
    func wait(until deadline: ContinuousClock.Instant) async {
        if isRaised {
            isRaised = false
            return
        }
        let timer = Task { [weak self] in
            do { try await Task.sleep(until: deadline, clock: .continuous) } catch { return }
            self?.raise()
        }
        await withCheckedContinuation { waiter = $0 }
        timer.cancel()
    }
}

/// Main-actor Quit/Restart gate. It asks the core what is in flight, confirms before stopping agents, flushes
/// drafts, waits a bounded time for stopped turns to settle through the change feed, then closes the workbench so
/// the data directory is released before the process ends. A restart relaunches the same bundle and data
/// directory only after this gate succeeds.
@MainActor
final class PeerSpecLifecycle: NSObject, NSApplicationDelegate {
    var model: WorkbenchViewModel?
    private var isTerminating = false
    private var didPrepareTermination = false
    private var isRestarting = false
    private let scheduleRelaunch: @MainActor (URL, URL) throws -> Void
    private let finishTermination: @MainActor () -> Void
    private let confirmStopAgents: @MainActor (QuitWarning, Bool) -> Bool
    private let closeWorkbench: @MainActor (WorkbenchViewModel) async throws -> Void
    private let settleTimeout: Duration

    override convenience init() {
        self.init(scheduleRelaunch: ApplicationRestart.scheduleRelaunch,
                  finishTermination: { NSApp.terminate(nil) })
    }

    /// `closeWorkbench` defaults to the real close; native checks that keep using the workbench after a confirmed
    /// quit inject a recorder and check the real close separately.
    init(scheduleRelaunch: @escaping @MainActor (URL, URL) throws -> Void,
         finishTermination: @escaping @MainActor () -> Void,
         confirmStopAgents: (@MainActor (QuitWarning, Bool) -> Bool)? = nil,
         closeWorkbench: (@MainActor (WorkbenchViewModel) async throws -> Void)? = nil,
         settleTimeout: Duration = .seconds(10)) {
        self.scheduleRelaunch = scheduleRelaunch
        self.finishTermination = finishTermination
        if let confirmStopAgents { self.confirmStopAgents = confirmStopAgents }
        else { self.confirmStopAgents = { Self.confirmActiveWork($0, restarting: $1) } }
        if let closeWorkbench { self.closeWorkbench = closeWorkbench }
        else { self.closeWorkbench = { try await $0.closeWorkbench() } }
        self.settleTimeout = settleTimeout
        super.init()
    }

    /// Cancelling this warning leaves provider cancellation and composer closure untouched.
    private static func confirmActiveWork(_ warning: QuitWarning, restarting: Bool) -> Bool {
        let alert = NSAlert()
        let action = restarting ? "restart" : "quit"
        if warning.stopsAgents {
            alert.messageText = "Agent sessions are still working."
            alert.informativeText = "\(restarting ? "Restarting" : "Quitting") stops the active sessions. Your discussions and saved work will remain available."
        } else {
            alert.messageText = "Peer Spec is still working."
            alert.informativeText = "\(restarting ? "Restarting" : "Quitting") interrupts the work below. Your discussions and saved work will remain available."
        }
        if !warning.lines.isEmpty {
            alert.informativeText += "\n\n" + warning.lines.map { "• \($0)" }.joined(separator: "\n")
        }
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Keep working")
        alert.addButton(withTitle: warning.stopsAgents ? "Stop sessions and \(action)" : "\(action.capitalized) anyway")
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
        guard let model, let conversations = model.conversations, let workbench = model.workbench else { return .terminateNow }
        isTerminating = true
        Task {
            do {
                let preparation = try await workbench.prepareShutdown()
                if preparation.requiresAgentStop || !preparation.isIdle {
                    guard confirmStopAgents(QuitWarning(preparation), isRestarting) else {
                        isTerminating = false
                        isRestarting = false
                        return
                    }
                }
            } catch {
                isTerminating = false
                isRestarting = false
                model.alert = WorkbenchAlert(title: "Unable to check active sessions", error: error)
                return
            }
            do {
                try await workbench.stopAllAgents()
            } catch {
                showStopFailure(error)
                isTerminating = false
                isRestarting = false
                return
            }
            let saved = await conversations.prepareToClose()
            // A submission admitted before closing may have finished setup while drafts flushed.
            // Reap that owned turn too before acknowledging application termination.
            do {
                try await workbench.stopAllAgents()
            } catch {
                conversations.cancelClose()
                isTerminating = false
                isRestarting = false
                model.alert = WorkbenchAlert(title: "Codex has not stopped", error: error)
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
            if shouldQuit {
                do {
                    try await waitForTurnsToSettle(workbench: workbench, changes: model.changes)
                } catch {
                    showStopFailure(error)
                    conversations.cancelClose()
                    isTerminating = false
                    isRestarting = false
                    return
                }
            }
            if shouldQuit && isRestarting {
                do {
                    guard let directory = model.dataDirectoryURL else {
                        throw CocoaError(.fileNoSuchFile, userInfo: [NSLocalizedDescriptionKey: "The active data directory is unavailable."])
                    }
                    try scheduleRelaunch(Bundle.main.bundleURL, directory)
                } catch {
                    shouldQuit = false
                    model.alert = WorkbenchAlert(title: "Unable to restart Peer Spec", error: error)
                }
            }
            if shouldQuit { await release(model) }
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

    private func showStopFailure(_ error: Error) {
        let alert = NSAlert()
        alert.messageText = "Codex has not confirmed it stopped."
        alert.informativeText = WorkbenchErrorPresentation.describe(error)
        alert.addButton(withTitle: "Keep working")
        alert.runModal()
    }

    /// Waits until no provider turn holds a reservation, woken by the change feed's run notices, for at most the
    /// settle timeout. Closing joins the stopped workers within its own bound, so a turn that outlives this wait
    /// is not an error.
    private func waitForTurnsToSettle(workbench: Workbench, changes: WorkbenchChanges?) async throws {
        let signal = RunNoticeSignal()
        changes?.observe(owner: self, ChangeHandlers(run: { _ in signal.raise() }, resync: { signal.raise() }))
        defer { changes?.stopObserving(owner: self) }
        let deadline = ContinuousClock.now.advanced(by: settleTimeout)
        while true {
            let preparation = try await workbench.prepareShutdown()
            if preparation.runningTurns.isEmpty || ContinuousClock.now >= deadline { return }
            await signal.wait(until: deadline)
        }
    }

    /// Closes the workbench so the data directory is free when the process exits or its relaunch starts. A
    /// failure is shown, and quitting continues: process exit releases the directory regardless.
    private func release(_ model: WorkbenchViewModel) async {
        do {
            try await closeWorkbench(model)
        } catch {
            let alert = NSAlert()
            alert.messageText = "Peer Spec could not finish closing its data folder."
            alert.informativeText = "\(WorkbenchErrorPresentation.describe(error))\n\nQuitting releases the folder."
            alert.addButton(withTitle: "Quit")
            alert.runModal()
        }
    }
}
