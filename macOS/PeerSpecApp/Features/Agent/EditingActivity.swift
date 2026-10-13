import AppKit
import SwiftUI

extension EditingMode {
    var label: String { switch self { case .parallelSessions: "Parallel"; case .sequentialSessions: "Sequential"; case .singleWorker: "Single worker" } }
}
extension ConflictPolicy {
    var label: String { switch self { case .currentBehavior: "Review changed targets"; case .cleanMerge: "Merge independent changes"; case .reconcileOverlap: "Merge and reconcile overlap" } }
}
extension EditingJobState {
    var label: String {
        switch self {
        case .queued: "Queued"; case .running: "Running"; case .waitingForReview: "Waiting for review"
        case .applied: "Applied"; case .alreadySatisfied: "Already satisfied"; case .noChanges: "No changes"
        case .failed: "Failed"; case .cancelled: "Stopped"; case .rejected: "Rejected"
        case .recoveryRequired: "Recovery required"; case .needsResubmission: "Needs resubmission"
        case .skipped: "Skipped"; case .needsClarification: "Needs clarification"
        case .superseded: "Replaced by a newer request"
        }
    }
}

extension EditingActivity {
    /// Typed queue state supplies stable wording; only a dispatch failure uses the captured diagnostic.
    var pauseDescription: String? {
        switch pauseReason {
        case .user: "Queue paused by you"
        case .restart: "Queue paused after restart"
        case .restoreFailed: "The editing queue could not be restored"
        case .requestFailed: "Queue paused: a request failed"
        case .resultRejected: "Queue paused: a result was rejected"
        case .needsClarification: "Queue paused: a request needs your answer"
        case .recoveryRequired: "Queue paused: a request needs source recovery"
        case .needsResubmission: "Queue paused: a request needs resubmission"
        case .dispatchFailed: reason ?? "Queue paused: dispatch failed"
        case nil: nil
        }
    }
}

/// Main-actor presentation of one Rust-owned specification queue; refresh never starts a provider.
@MainActor
final class EditingActivityPresentation: ObservableObject {
    let workbench: Workbench
    let specificationID: String
    @Published private(set) var snapshot: EditingActivity?
    @Published private(set) var failure: String?
    @Published private(set) var isSaving = false
    @Published private(set) var isConfirmingRunNow = false
    @Published var selection: String?
    @Published var models: [AgentModel] = []
    @Published private(set) var dispatchFailure: String?
    private var queueObservers: Set<UUID> = []
    private var refreshTask: Task<Void, Never>?
    private var isRefreshRepeated = false
    @Published var isPresented = false {
        didSet { nativePopover?.updatePresentation() }
    }
    @Published var presentationSize = CGSize(width: 720, height: 520)
    weak var toolbarAnchor: NSButton?
    private var nativePopover: EditingActivityPopover?
    private var isVisible: Bool { isPresented && toolbarAnchor?.window?.isVisible == true }
    var openOrigin: @MainActor (String) async throws -> Void = { _ in throw WorkbenchError.unavailable("Originating chat is unavailable.") }
    var sourceDidChange: @MainActor (String, Set<String>) -> Void = { _, _ in }
    @Published private(set) var questions: [String: [AgentQuestionSession]] = [:]
    @Published private(set) var updateReceipts: [String: AgentSteering] = [:]
    /// Updates whose submission outcome is unknown, by job; each is checked against the core before it is resent.
    @Published private(set) var pendingUpdates: [String: SubmitRequest] = [:]
    private var reviews: [String: ProposalReviewSession] = [:]


    init(workbench: Workbench, changes: WorkbenchChanges, specificationID: String) {
        self.workbench = workbench
        self.specificationID = specificationID
        observeChanges(changes)
    }
    deinit { refreshTask?.cancel() }

    /// Returns the waiting admission for this chat; the core gives only waiting jobs a queue position, so
    /// superseded history never occupies one.
    func queuedJob(conversationID: String?) -> EditingJob? {
        guard let conversationID else { return nil }
        return snapshot?.jobs.first { $0.conversationId == conversationID && $0.queuePosition != nil }
    }

    /// The one-based position the core assigned in the ordered queue, including explicitly paused waiting sessions.
    func queuePosition(conversationID: String?) -> UInt64? {
        queuedJob(conversationID: conversationID)?.queuePosition
    }

    /// The waiting jobs' identifiers in the core's queue order, the basis of every reorder command.
    private var queuedJobIDs: [String] {
        (snapshot?.jobs ?? []).compactMap { job in job.queuePosition.map { (job.jobId, $0) } }
            .sorted { $0.1 < $1.1 }.map { $0.0 }
    }

    /// Originating sessions share queue state, including a stop grace period, across all presentations.
    func sessionJob(conversationID: String?) -> EditingJob? {
        guard let conversationID else { return nil }
        return snapshot?.jobs.first {
            $0.conversationId == conversationID && $0.mode != .parallelSessions
                && ($0.run.status.isActive || $0.canResume || [.queued, .running, .waitingForReview, .needsResubmission, .recoveryRequired, .needsClarification].contains($0.state))
        }
    }

    func stopSession(_ job: EditingJob) {
        command { _ in try await self.workbench.stopEditingSession(jobId: job.jobId, version: job.version) }
    }

    func resumeSession(_ job: EditingJob) {
        command { _ in try await self.workbench.resumeEditingSession(jobId: job.jobId, version: job.version, newRunId: UUID().uuidString) }
    }

    /// Mounted composers and session rows share one read-only specification observation lifetime.
    func beginObservingQueue(_ observer: UUID) {
        queueObservers.insert(observer)
        // Run and steering notices were ignored while nothing displayed them.
        requestRefresh()
    }

    func endObservingQueue(_ observer: UUID) {
        queueObservers.remove(observer)
    }

    /// Reuses one native popover across SwiftUI toolbar replacements; unmounted buttons cannot take ownership.
    fileprivate func attach(_ button: NSButton) {
        guard button.window != nil else { return }
        toolbarAnchor = button
        if nativePopover == nil { nativePopover = EditingActivityPopover(activity: self) }
        nativePopover?.updatePresentation()
    }

    fileprivate func detach(_ button: NSButton) {
        guard toolbarAnchor === button else { return }
        toolbarAnchor = nil
        // SwiftUI can dismantle the anchor while destroying its hosting graph. Publishing here
        // reenters that graph and violates Swift's exclusive access to its pending transactions.
        Task { [weak self] in
            guard let self, toolbarAnchor == nil, isPresented else { return }
            isPresented = false
        }
    }

    /// Reads the queue and, while shown, its questions and update receipts. A request made during a read repeats
    /// the read once, so the state shown is never older than the last notice. A failed read is shown; the next
    /// notice reads again.
    func refresh() async {
        if let refreshTask {
            isRefreshRepeated = true
            await refreshTask.value
            return
        }
        let task = Task<Void, Never> { [weak self] in
            repeat {
                guard let self else { return }
                isRefreshRepeated = false
                await refreshSnapshot()
            } while self?.isRefreshRepeated == true
            self?.refreshTask = nil
        }
        refreshTask = task
        await task.value
    }

    private func refreshSnapshot() async {
        do {
            snapshot = try await workbench.editingActivity(specificationId: specificationID)
            // Memory only: why the dispatcher stopped without recording a pause, until the queue is resumed.
            dispatchFailure = workbench.editingDispatchFailure(specificationId: specificationID)
            failure = nil
            if isVisible { await refreshQuestions() }
        }
        catch { failure = WorkbenchErrorPresentation.describe(error) }
    }

    /// Registers for the notices that change what Activity shows. Reading Activity never dispatches work: the
    /// core's dispatchers own that, and these handlers only re-read.
    private func observeChanges(_ changes: WorkbenchChanges) {
        changes.observe(owner: self, ChangeHandlers(
            run: { [weak self] runID in self?.runDidChange(runID) },
            steering: { [weak self] runID in self?.runDidChange(runID) },
            editing: { [weak self] id in self?.requestRefresh(ifSpecification: id) },
            recovery: { [weak self] id in self?.requestRefresh(ifSpecification: id) },
            resync: { [weak self] in self?.requestRefresh() }
        ))
    }

    private func requestRefresh(ifSpecification id: String? = nil) {
        guard id == nil || id == specificationID else { return }
        Task { await refresh() }
    }

    /// Run and steering progress matters to a shown job only while something displays it: the open dropdown or
    /// a mounted composer. Queue-level changes arrive as `editing` notices and always refresh.
    private func runDidChange(_ runID: String) {
        guard isVisible || !queueObservers.isEmpty,
              snapshot?.jobs.contains(where: { $0.run.runId == runID }) == true else { return }
        requestRefresh()
    }

    private func refreshQuestions() async {
        guard let snapshot else { return }
        do {
            for job in snapshot.jobs where job.run.status.isActive || questions[job.jobId] != nil {
                let drafts = try await workbench.listAgentQuestionDrafts(runId: job.run.runId)
                questions[job.jobId] = drafts.map { draft in
                    let existing = questions[job.jobId]?.first { $0.saved.request.requestId == draft.request.requestId }
                    let question = existing ?? AgentQuestionSession(workbench: workbench, draft: draft, run: job.run)
                    question.refresh(draft: draft, run: job.run)
                    return question
                }
            }
            for (jobID, receipt) in updateReceipts where receipt.status == .queued || receipt.status == .sending || receipt.status == .uncertain {
                updateReceipts[jobID] = try await workbench.agentSteering(requestId: receipt.requestId)
            }
        } catch { failure = WorkbenchErrorPresentation.describe(error) }
    }
    func showOrigin(_ job: EditingJob) { Task { do { try await openOrigin(job.conversationId); isPresented = false } catch { failure = WorkbenchErrorPresentation.describe(error) } } }
    func showChanges(_ job: EditingJob) {
        guard let proposalID = job.proposalId else { return }
        Task {
            do {
                let detail = try await workbench.previewProposal(proposalId: proposalID)
                let review = reviews[job.conversationId] ?? ProposalReviewSession(workbench: workbench, sourceDidChange: sourceDidChange,
                                                                                decisionDidFinish: { [weak self] _ in await self?.refresh() })
                reviews[job.conversationId] = review
                await review.load(conversationID: job.conversationId)
                review.show(detail.summary)
            } catch { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }
    /// Posts one explicit attributed update and steers the job's live turn in one core submission. The submission
    /// identity is also the steering request identity. An attempt whose outcome is unknown is retained, and the
    /// next check asks the core what it recorded before anything is sent again, so an update is never posted or
    /// delivered twice.
    func sendUpdate(_ job: EditingJob, text: String) {
        guard job.run.status == .running, pendingUpdates[job.jobId] == nil, updateReceipts[job.jobId]?.status != .uncertain else { return }
        command { _ in
            let draft = try await self.workbench.startReplyDraft(conversationId: job.conversationId, draftId: UUID().uuidString)
            let saved = try await self.workbench.saveDraft(draftId: draft.id, expectedRevision: draft.revision, title: draft.title, body: text)
            // Steering never starts another turn: an ended job refuses with its typed reason and keeps nothing posted.
            let mode = SubmitMode.steer(allowNewTurn: false)
            let request = SubmitRequest(
                draftId: saved.id, draftRevision: saved.revision, submissionId: UUID().uuidString,
                contentDigest: SubmissionDigest.hex(body: saved.body, mode: mode, targetRun: job.run.runId),
                mode: mode, targetRun: job.run.runId, choice: nil, refinementId: nil)
            try await self.submitUpdate(request, jobID: job.jobId)
            return try await self.workbench.editingActivity(specificationId: self.specificationID)
        }
    }
    private func submitUpdate(_ request: SubmitRequest, jobID: String) async throws {
        let receipt: SubmitReceipt
        do {
            receipt = try await workbench.submitAndAct(request: request)
        } catch {
            if WorkbenchErrorPresentation.mayHaveTakenEffect(error) { pendingUpdates[jobID] = request }
            else { pendingUpdates.removeValue(forKey: jobID) }
            throw error
        }
        pendingUpdates.removeValue(forKey: jobID)
        updateReceipts[jobID] = try await workbench.agentSteering(requestId: receipt.submissionId)
    }
    func checkUpdate(_ job: EditingJob) {
        command { _ in
            if let request = self.pendingUpdates[job.jobId] {
                if let receipt = try await self.workbench.submissionReceipt(submissionId: request.submissionId) {
                    self.pendingUpdates.removeValue(forKey: job.jobId)
                    self.updateReceipts[job.jobId] = try await self.workbench.agentSteering(requestId: receipt.submissionId)
                } else {
                    // The core recorded nothing, so sending the same identity again cannot duplicate the update.
                    try await self.submitUpdate(request, jobID: job.jobId)
                }
            } else if let receipt = self.updateReceipts[job.jobId] { self.updateReceipts[job.jobId] = try await self.workbench.agentSteering(requestId: receipt.requestId) }
            return try await self.workbench.editingActivity(specificationId: self.specificationID)
        }
    }
    func revise(_ job: EditingJob, instruction: String, requires: String?) {
        command { view in try await self.workbench.reviseQueuedEdit(jobId: job.jobId, version: job.version, queueRevision: view.revision, newId: UUID().uuidString, instruction: instruction, requires: requires) }
    }
    /// Retries the core-admitted captured input; a voluntary pause remains in place.
    func retry(_ job: EditingJob) {
        guard job.canRetry else { return }
        command { _ in try await self.workbench.retryEditingJob(jobId: job.jobId, version: job.version, newId: UUID().uuidString) }
    }

    /// The provider seam owns compaction availability; absence means no provider is configured.
    var compactUnavailableReason: String? {
        switch snapshot?.compactContext {
        case .available: nil
        case .unavailable: "The worker provider does not support context compaction."
        case nil: "Configure a worker provider before compacting its context."
        }
    }

    func nextContext(compact: Bool) {
        command { view in try await self.workbench.nextWorkerContext(specificationId: self.specificationID, revision: view.revision, compact: compact) }
    }
    /// Whether the core admits Run now for the request (`can_run_now`) and no command or confirmation of this
    /// presentation is in flight.
    func canRunNow(_ job: EditingJob) -> Bool {
        job.canRunNow && !isSaving && !isConfirmingRunNow
    }

    /// Preserves the admitted request identity and inputs; Rust validates capacity and source fences again at execution.
    func requestRunNow(_ job: EditingJob) {
        guard canRunNow(job), let window = toolbarAnchor?.window else { return }
        isConfirmingRunNow = true
        Task {
            defer { isConfirmingRunNow = false }
            let alert = NSAlert()
            alert.messageText = "Run this request now?"
            alert.informativeText = "Runs alongside other sessions. Their changes may conflict."
            alert.alertStyle = .warning
            alert.addButton(withTitle: "Cancel").keyEquivalent = "\r"
            alert.addButton(withTitle: "Run now").keyEquivalent = ""
            let response = await withCheckedContinuation { continuation in
                alert.beginSheetModal(for: window) { continuation.resume(returning: $0) }
            }
            guard response == .alertSecondButtonReturn else { return }
            command { _ in
                do {
                    _ = try await self.workbench.runQueuedEditNow(jobId: job.jobId, version: job.version)
                    return try await self.workbench.editingActivity(specificationId: self.specificationID)
                } catch {
                    let operationError = error
                    // An acknowledgement may fail after admission; reconcile identity before exposing another action.
                    do {
                        self.snapshot = try await self.workbench.editingActivity(specificationId: self.specificationID)
                    } catch {
                        throw WorkbenchError.unavailable("\(WorkbenchErrorPresentation.describe(operationError)) Activity could not be refreshed: \(WorkbenchErrorPresentation.describe(error))")
                    }
                    throw operationError
                }
            }
        }
    }
    func prepareToClose() async -> Bool {
        var saved = true
        for sessions in questions.values { for question in sessions { if !(await question.prepareToClose()) { saved = false } } }
        for review in reviews.values { await review.prepareToClose() }
        return saved
    }
    func cancelClose() { questions.values.flatMap { $0 }.forEach { $0.cancelClose() }; reviews.values.forEach { $0.cancelClose() } }
    /// Opens the same toolbar popover; another chat's receipt first navigates to its live origin.
    func show(jobID: String? = nil) {
        if let jobID { selection = jobID }
        Task {
            if toolbarAnchor?.window == nil {
                guard let job = snapshot?.jobs.first(where: { $0.jobId == selection }) else {
                    failure = "Open this specification to view its activity."
                    return
                }
                do { try await openOrigin(job.conversationId) }
                catch { failure = WorkbenchErrorPresentation.describe(error); return }
            }
            isPresented = true
        }
    }

    /// Saves the selected mode; Rust applies it after existing editing work settles.
    func selectMode(_ mode: EditingMode) {
        command { view in
            let updated = try await self.workbench.selectEditingMode(specificationId: self.specificationID, mode: mode, revision: view.revision)
            return updated
        }
    }
    func pause() { command { view in try await self.workbench.pauseEditingQueue(specificationId: self.specificationID, revision: view.revision) } }
    func resume(continueAfterFailure: Bool = false) { command { view in try await self.workbench.resumeEditingQueue(specificationId: self.specificationID, revision: view.revision, continueAfterFailure: continueAfterFailure) } }
    /// Calls `didSave` only after Rust acknowledges these options and the displayed snapshot is updated.
    func saveOptions(_ options: EditingOptions?, didSave: @escaping @MainActor () -> Void = {}) {
        command(didSucceed: didSave) { view in
            try await self.workbench.saveSpecificationEditingOptions(specificationId: self.specificationID, options: options, revision: view.revision)
        }
    }
    func remove(_ job: EditingJob) {
        command { _ in try await self.workbench.cancelQueuedEdit(jobId: job.jobId, version: job.version); return try await self.workbench.editingActivity(specificationId: self.specificationID) }
    }
    func stop(_ job: EditingJob) {
        command { _ in _ = try await self.workbench.stopAgent(runId: job.run.runId); return try await self.workbench.editingActivity(specificationId: self.specificationID) }
    }
    func move(_ job: EditingJob, offset: Int) {
        var order = queuedJobIDs
        guard let index = order.firstIndex(of: job.jobId), order.indices.contains(index + offset) else { return }
        order.swapAt(index, index + offset)
        reorder(order)
    }
    func move(_ draggedID: String, before targetID: String) {
        var order = queuedJobIDs
        guard draggedID != targetID, let index = order.firstIndex(of: draggedID), order.contains(targetID) else { return }
        order.remove(at: index)
        guard let target = order.firstIndex(of: targetID) else { return }
        order.insert(draggedID, at: target); reorder(order)
    }
    private func reorder(_ order: [String]) { command { view in try await self.workbench.reorderEditingQueue(specificationId: self.specificationID, revision: view.revision, jobIds: order) } }
    private func command(didSucceed: @escaping @MainActor () -> Void = {}, _ operation: @escaping @MainActor (EditingActivity) async throws -> EditingActivity) {
        guard let snapshot, !isSaving else { return }
        isSaving = true
        Task { defer { isSaving = false }
            do {
                self.snapshot = try await operation(snapshot)
                dispatchFailure = workbench.editingDispatchFailure(specificationId: specificationID)
                failure = nil
                didSucceed()
            }
            catch { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }
}

/// Compact inspector access preserves the reader and composer width in the production toolbar.
struct EditingActivityButton: View {
    @ObservedObject var activity: EditingActivityPresentation
    var body: some View {
        ActivityPopoverButton(title: "Activity", symbol: activity.snapshot?.needsAttention == true ? "exclamationmark.circle" : "list.bullet.rectangle", identifier: "agent-activity",
                              isPresented: $activity.isPresented, activity: activity) {
            EditingActivityView(activity: activity)
                .frame(width: activity.presentationSize.width, height: activity.presentationSize.height)
        }
        .frame(width: 32, height: 22)
        .task { await activity.refresh() }
    }
}

/// Original-chat receipt links to the same durable job without exposing another chat's transcript.
struct EditingReceiptView: View {
    @ObservedObject var activity: EditingActivityPresentation
    let conversationID: String?
    var body: some View {
        if let view = activity.snapshot,
           let job = view.jobs.filter({ $0.conversationId == conversationID && $0.state != .skipped }).max(by: { $0.submissionOrder < $1.submissionOrder }) {
            VStack(alignment: .trailing, spacing: 6) {
                if job.mode != .parallelSessions, let reason = view.pauseDescription {
                    Button(reason) { activity.show(jobID: job.jobId) }
                        .buttonStyle(.borderless).font(.caption).foregroundStyle(.secondary)
                        .accessibilityIdentifier("editing-receipt-pause-reason")
                }
                HStack {
                    Spacer(minLength: 0)
                    if let position = job.queuePosition {
                        Text("Queued · Queue position \(position)")
                            .font(.caption).foregroundStyle(.secondary)
                            .accessibilityIdentifier("editing-receipt-queue-position")
                    }
                    if job.state == .queued, job.mode == .sequentialSessions {
                        Button("Run now") { activity.requestRunNow(job) }
                            .buttonStyle(.borderless).font(.caption)
                            .disabled(!activity.canRunNow(job))
                            .help(job.requiresJobId == nil ? "Run this queued request alongside other sessions" : "Requests with a required result must stay in the queue")
                            .accessibilityIdentifier("editing-receipt-run-now")
                    }
                    if job.canRetry {
                        Button("Retry") { activity.retry(job) }
                            .buttonStyle(.borderless).font(.caption).disabled(activity.isSaving)
                            .accessibilityIdentifier("editing-receipt-retry")
                    }
                    Button("Show activity") { activity.show(jobID: job.jobId) }
                        .buttonStyle(.borderless).font(.caption)
                }
            }
            .accessibilityElement(children: .contain)
        }
    }
}

/// Uses AppKit's explicit lower anchor because SwiftUI may place compact macOS popovers beside the button.
@MainActor
private struct ActivityPopoverButton: NSViewRepresentable {
    let title: String
    let symbol: String
    let identifier: String
    @Binding var isPresented: Bool
    let activity: EditingActivityPresentation?
    let content: AnyView

    init<Content: View>(title: String, symbol: String, identifier: String,
                       isPresented: Binding<Bool>, activity: EditingActivityPresentation? = nil,
                       @ViewBuilder content: () -> Content) {
        self.title = title
        self.symbol = symbol
        self.identifier = identifier
        _isPresented = isPresented
        self.activity = activity
        self.content = AnyView(content())
    }

    func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

    func makeNSView(context: Context) -> ActivityAnchorButton {
        let button = ActivityAnchorButton(title: "", target: context.coordinator, action: #selector(Coordinator.toggle))
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
        button.bezelStyle = .rounded
        button.isBordered = activity == nil
        button.setButtonType(.momentaryPushIn)
        button.imagePosition = .imageOnly
        button.setAccessibilityLabel(title)
        button.setAccessibilityIdentifier(identifier)
        button.toolTip = title
        button.didAttach = { [weak coordinator = context.coordinator, weak button] in
            if let button { coordinator?.updatePresentation(from: button) }
        }
        return button
    }

    func updateNSView(_ button: ActivityAnchorButton, context: Context) {
        let coordinator = context.coordinator
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)
        button.toolTip = activity?.snapshot?.needsAttention == true ? "Activity · Needs attention" : title
        button.setAccessibilityValue(activity?.snapshot?.needsAttention == true ? "Needs attention" : nil)
        if coordinator.parent.activity !== activity,
           coordinator.parent.activity?.toolbarAnchor === button {
            coordinator.parent.activity?.detach(button)
        }
        coordinator.parent = self
        coordinator.updatePresentation(from: button)
    }

    static func dismantleNSView(_ button: ActivityAnchorButton, coordinator: Coordinator) {
        button.didAttach = nil
        coordinator.presentationTask?.cancel()
        // The settings binding belongs to the view being destroyed. Closing its native resource
        // must not invoke a delegate that writes back into that SwiftUI graph.
        coordinator.settingsPopover?.delegate = nil
        Task { coordinator.settingsPopover?.close() }
        coordinator.parent.activity?.detach(button)
    }

    /// A toolbar coordinator forwards Activity state to its durable owner; only settings own a local popover.
    @MainActor
    final class Coordinator: NSObject, NSPopoverDelegate {
        var parent: ActivityPopoverButton
        let settingsPopover: NSPopover?
        let settingsHosting: NSHostingController<AnyView>?
        var presentationTask: Task<Void, Never>?

        init(parent: ActivityPopoverButton) {
            self.parent = parent
            if parent.activity == nil {
                let popover = NSPopover()
                let hosting = NSHostingController(rootView: parent.content)
                settingsPopover = popover
                settingsHosting = hosting
                super.init()
                popover.behavior = .transient
                popover.contentViewController = hosting
                popover.delegate = self
            } else {
                settingsPopover = nil
                settingsHosting = nil
                super.init()
            }
        }

        func updatePresentation(from button: NSButton) {
            if let activity = parent.activity {
                activity.attach(button)
                return
            }
            // Read the binding during the representable update so SwiftUI tracks changes before deferred layout.
            let requestedPresentation = parent.isPresented
            let requestedContent = parent.content
            // Finish SwiftUI layout before measuring or presenting native settings content.
            presentationTask?.cancel()
            presentationTask = Task { [weak self, weak button] in
                guard !Task.isCancelled, let self, let button,
                      let popover = settingsPopover, let hosting = settingsHosting else { return }
                if requestedPresentation, button.window != nil {
                    hosting.rootView = requestedContent
                    hosting.view.layoutSubtreeIfNeeded()
                    popover.contentSize = hosting.view.fittingSize
                    button.window?.contentView?.superview?.layoutSubtreeIfNeeded()
                    let lowerEdge: NSRectEdge = button.isFlipped ? .maxY : .minY
                    popover.show(relativeTo: button.bounds, of: button, preferredEdge: lowerEdge)
                } else if popover.isShown { popover.close() }
            }
            button.setAccessibilityLabel(parent.title)
        }

        @objc func toggle() { parent.isPresented.toggle() }

        func popoverDidClose(_ notification: Notification) {
            if parent.isPresented { parent.isPresented = false }
        }
    }
}

/// Owns one Activity popup per specification, independently of disposable toolbar coordinators.
/// Its weak backreference and clearing closed content avoid retaining the observable presentation through its hosted view.
@MainActor
private final class EditingActivityPopover: NSObject, NSPopoverDelegate {
    private weak var activity: EditingActivityPresentation?
    private let popover = NSPopover()
    private let hosting = NSHostingController(rootView: AnyView(EmptyView()))
    private var presentationTask: Task<Void, Never>?
    private weak var displayedAnchor: NSButton?
    private var isClosing = false

    init(activity: EditingActivityPresentation) {
        self.activity = activity
        super.init()
        popover.behavior = .transient
        popover.contentViewController = hosting
        popover.delegate = self
    }

    func updatePresentation() {
        guard let activity, activity.isPresented else {
            presentationTask?.cancel()
            if popover.isShown && !isClosing {
                isClosing = true
                popover.close()
            }
            return
        }
        guard !isClosing else { return }
        // The hosted Activity observes its own state; ordinary selection and snapshot changes need no native layout work.
        if popover.isShown && displayedAnchor === activity.toolbarAnchor { return }
        presentationTask?.cancel()
        // Toolbar layout and its new anchor must finish mounting before the native resource measures them.
        presentationTask = Task { [weak self] in
            guard !Task.isCancelled, let self, let activity = self.activity,
                  activity.isPresented, let button = activity.toolbarAnchor, button.window != nil else { return }
            let wasShown = popover.isShown
            if !wasShown {
                hosting.rootView = AnyView(EditingActivityView(activity: activity)
                    .frame(width: activity.presentationSize.width, height: activity.presentationSize.height))
            }
            hosting.view.layoutSubtreeIfNeeded()
            if !wasShown || displayedAnchor !== button {
                popover.contentSize = hosting.view.fittingSize
                button.window?.contentView?.superview?.layoutSubtreeIfNeeded()
                let lowerEdge: NSRectEdge = button.isFlipped ? .maxY : .minY
                popover.show(relativeTo: button.bounds, of: button, preferredEdge: lowerEdge)
                displayedAnchor = button
            }
            if !wasShown { await activity.refresh() }
        }
    }

    func popoverDidClose(_ notification: Notification) {
        let wasClosing = isClosing
        isClosing = false
        presentationTask?.cancel()
        displayedAnchor = nil
        // Preserve rendered content through AppKit's close animation, then release its observed presentation.
        hosting.rootView = AnyView(EmptyView())
        if wasClosing && activity?.isPresented == true {
            // A new explicit opening may arrive while the prior close animation is still finishing.
            updatePresentation()
        } else if activity?.isPresented == true {
            activity?.isPresented = false
        }
    }
}

/// Presents a requested popover when navigation attaches a new toolbar button to its window.
@MainActor
private final class ActivityAnchorButton: NSButton {
    var didAttach: (@MainActor () -> Void)?
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { didAttach?() }
    }
}

/// Native activity keeps execution order separate from document anchors and discussion order.
struct EditingActivityView: View {
    @ObservedObject var activity: EditingActivityPresentation
    @State private var showsConfiguration = false
    @State private var optionsDraft: EditingOptions?

    var body: some View {
        VStack(spacing: 0) {
            if let view = activity.snapshot {
                header(view)
                if let blocker = view.blocker, let firstBlockerID = blocker.jobIds.first {
                    HStack(spacing: 10) {
                        Label(blockedQueueDescription(blocker, jobs: view.jobs), systemImage: "exclamationmark.circle")
                            .font(.caption).foregroundStyle(.secondary)
                        Spacer(minLength: 8)
                        Button("Show request") { activity.selection = firstBlockerID }
                            .controlSize(.small)
                            .accessibilityIdentifier("show-blocked-request")
                        // Only ended requests can be skipped; recovery and resubmission need the person's own action.
                        if blocker.kind == .needsAttention {
                            Button(blocker.jobIds.count == 1 ? "Skip and resume" : "Skip \(blocker.jobIds.count) and resume") { activity.resume(continueAfterFailure: true) }
                                .controlSize(.small).disabled(activity.isSaving)
                                .help("Mark these requests as skipped and resume the queue. Requests that require their result will fail and offer Retry or revision.")
                                .accessibilityIdentifier("skip-blocked-requests")
                        }
                    }
                    .padding(.horizontal, 16).padding(.bottom, 12)
                }
                Divider()
                if view.jobs.isEmpty {
                    emptyState(title: "No activity yet", detail: "Agent requests for this specification will appear here.")
                } else {
                    HSplitView {
                        VStack(spacing: 0) {
                            HStack {
                                Text("Requests").font(.subheadline.weight(.semibold))
                                Spacer()
                                EditingQueueArrows(activity: activity)
                                Text("\(view.jobs.count)").font(.caption).foregroundStyle(.secondary)
                                    .accessibilityIdentifier("editing-request-count")
                            }.padding(.horizontal, 14).padding(.vertical, 10)
                            Divider()
                            List(selection: $activity.selection) {
                                ForEach(view.jobs.sorted { $0.submissionOrder > $1.submissionOrder }, id: \.jobId) { job in
                                    if job.queuePosition != nil, view.effectiveMode != .parallelSessions {
                                        historyRow(job, view: view)
                                            .draggable(job.jobId)
                                            .dropDestination(for: String.self) { ids, _ in
                                                guard let id = ids.first else { return false }
                                                activity.move(id, before: job.jobId)
                                                return true
                                            }
                                    } else {
                                        historyRow(job, view: view)
                                    }
                                }
                            }.listStyle(.inset)
                        }.frame(minWidth: 240, idealWidth: 290, maxWidth: 320)
                        if let job = view.jobs.first(where: { $0.jobId == activity.selection }) {
                            EditingJobDetail(job: job, activity: activity).id(job.jobId).frame(minWidth: 300)
                        } else {
                            emptyState(title: "Select a request", detail: "Inspect its instruction, progress and outcome.")
                                .frame(minWidth: 300)
                        }
                    }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            if let failure = activity.failure {
                Divider()
                InlineNotice(message: failure).padding(12)
            }
            if let stopped = activity.dispatchFailure {
                Divider()
                InlineNotice(
                    message: "\(stopped)\nResume the queue to continue.",
                    title: "The queue stopped dispatching work", severity: .warning
                )
                .padding(12)
                .accessibilityIdentifier("activity-dispatch-failure")
            }
        }
        .frame(minWidth: 640, minHeight: 420)
        .background(Color(nsColor: .windowBackgroundColor))
        .onAppear { if optionsDraft == nil { optionsDraft = activity.snapshot?.options } }
        .onChange(of: activity.snapshot?.options) { previous, current in
            if optionsDraft == nil || optionsDraft == previous { optionsDraft = current }
        }
    }

    private func header(_ view: EditingActivity) -> some View {
        HStack(alignment: .top, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                Text("Activity").font(.headline)
                Text(executionDescription(view.effectiveMode)).font(.caption).foregroundStyle(.secondary)
                if view.modeChangePending {
                    Label("Next mode: \(view.selectedMode.label) · Finishing existing work", systemImage: "clock")
                        .font(.caption).foregroundStyle(.secondary)
                }
                if view.effectiveMode != .parallelSessions, let reason = view.pauseDescription {
                    Text(reason).font(.caption).foregroundStyle(.secondary)
                        .accessibilityIdentifier("activity-pause-reason")
                }
                if view.selectedMode == .singleWorker, view.effectiveMode == .singleWorker, let action = view.nextContextAction {
                    Text("Next worker request: \(action == "Fresh" ? "Fresh context" : "Compaction")")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 8)
            HStack(spacing: 8) {
                if view.effectiveMode != .parallelSessions {
                    Button { view.paused ? activity.resume() : activity.pause() } label: {
                        Label(view.paused ? "Resume" : "Pause", systemImage: view.paused ? "play.fill" : "pause.fill")
                            .labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderless)
                    .help(view.paused ? "Resume queued work" : "Pause after the current request")
                    .accessibilityIdentifier("toggle-editing-queue")
                    .disabled(activity.isSaving)
                }
                if view.selectedMode == .singleWorker, view.effectiveMode == .singleWorker {
                    Menu {
                        Button("Fresh context for next request") { activity.nextContext(compact: false) }
                        Button("Compact before next request") { activity.nextContext(compact: true) }
                            .disabled(activity.compactUnavailableReason != nil)
                            .help(activity.compactUnavailableReason ?? "Compact the worker context before the next request")
                        if let reason = activity.compactUnavailableReason { Text(reason) }
                    } label: {
                        Label("Worker context", systemImage: "arrow.triangle.2.circlepath").labelStyle(.iconOnly)
                    }
                    .fixedSize().disabled(activity.isSaving)
                    .help("Worker context for the next submitted request")
                }
                ActivityPopoverButton(title: "Activity settings", symbol: "slider.horizontal.3", identifier: "configure-activity-settings",
                                      isPresented: $showsConfiguration) {
                    configuration(view)
                }.frame(width: 32, height: 22)
            }.controlSize(.regular)
        }.padding(16)
    }

    private func configuration(_ view: EditingActivity) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Activity settings").font(.headline)
                Spacer()
                Button { showsConfiguration = false } label: {
                    Label("Close settings", systemImage: "xmark").labelStyle(.iconOnly)
                }.buttonStyle(.plain).help("Close settings")
            }
            if let optionsDraft {
                EditingOptionsForm(options: optionsDraft, models: activity.models,
                                   usesAppDefault: view.usesAppDefault, selectedMode: view.selectedMode) { value in
                    if let value { self.optionsDraft = value }
                    else {
                        activity.saveOptions(nil) {
                            self.optionsDraft = activity.snapshot?.options
                            showsConfiguration = false
                        }
                    }
                }
                .disabled(activity.isSaving)
                Divider()
                HStack {
                    if activity.isSaving { ProgressView().controlSize(.small) }
                    Spacer()
                    Button("Cancel") { self.optionsDraft = view.options; showsConfiguration = false }
                    Button("Save") {
                        activity.saveOptions(optionsDraft) {
                            self.optionsDraft = activity.snapshot?.options
                            showsConfiguration = false
                        }
                    }
                        .buttonStyle(.borderedProminent)
                        .accessibilityIdentifier("save-worker-settings")
                }.disabled(activity.isSaving)
            }
        }.padding(18).frame(width: 560)
    }

    private func executionDescription(_ mode: EditingMode) -> String {
        switch mode {
        case .parallelSessions: "Agent sessions run in parallel"
        case .sequentialSessions: "Agent sessions run in sequence"
        case .singleWorker: "A single worker runs submitted requests"
        }
    }

    /// Words the core's typed blocker; `jobs` supplies only the state of a single blocking request for its wording.
    private func blockedQueueDescription(_ blocker: QueueBlocker, jobs: [EditingJob]) -> String {
        let count = blocker.jobIds.count
        switch blocker.kind {
        case .needsAttention:
            guard count == 1, let job = jobs.first(where: { $0.jobId == blocker.jobIds[0] }) else {
                return "\(count) requests block the queue"
            }
            switch job.state {
            case .failed: return "A failed request blocks the queue"
            case .rejected: return "A rejected request blocks the queue"
            case .needsClarification: return "A request needs your answer before the queue can continue"
            default: return "A request blocks the queue"
            }
        case .recoveryRequired:
            return count == 1 ? "A request needs recovery before the queue can continue"
                : "\(count) requests need recovery before the queue can continue"
        case .needsResubmission:
            return count == 1 ? "A waiting request needs to be resubmitted before the queue can continue"
                : "\(count) waiting requests need to be resubmitted before the queue can continue"
        }
    }

    private func emptyState(title: String, detail: String) -> some View {
        VStack(spacing: 10) {
            Image(systemName: "list.bullet.rectangle").font(.system(size: 28)).foregroundStyle(.tertiary)
            Text(title).font(.headline)
            Text(detail).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }.padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func historyRow(_ job: EditingJob, view: EditingActivity) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                if job.run.status.isActive { ProgressView().controlSize(.mini) }
                Text(job.state.label).font(.caption.weight(.semibold))
                    .foregroundStyle(job.needsAttention ? Color.orange : Color.secondary)
                Spacer(minLength: 4)
                if let position = job.queuePosition {
                    Text("Queue position \(position)").font(.caption2).foregroundStyle(.secondary)
                }
            }
            Text(job.instruction).font(.body).lineLimit(2)
            Text(job.submittedAt.map { ConversationSession.messageTimestamp($0).detail } ?? "Time unavailable")
                .font(.caption2).foregroundStyle(.secondary)
        }
        .padding(.vertical, 7)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .tag(job.jobId)
        .accessibilityIdentifier("activity-job-\(job.jobId)")
        .contextMenu {
            if job.queuePosition != nil {
                Button("Remove request") { activity.remove(job) }
            }
            if job.canRetry { Button("Retry") { activity.retry(job) }.disabled(activity.isSaving) }
            if job.run.status.isActive { Button("Stop this job") { activity.stop(job) } }
        }
    }
}

/// Header arrows move the selected queued request in execution order while chronological history stays fixed.
private struct EditingQueueArrows: View {
    @ObservedObject var activity: EditingActivityPresentation
    /// The selected request when it is waiting in the queue; only waiting requests have a queue position.
    private var selected: EditingJob? {
        activity.snapshot?.jobs.first { $0.jobId == activity.selection && $0.queuePosition != nil }
    }

    /// The core states whether swapping with the neighbor keeps every prerequisite first.
    private func canMove(_ offset: Int) -> Bool {
        guard !activity.isSaving, let selected else { return false }
        return offset < 0 ? selected.canMoveEarlier : selected.canMoveLater
    }

    var body: some View {
        HStack(spacing: 4) {
            Button { if let selected { activity.move(selected, offset: -1) } } label: {
                Label("Move earlier in queue", systemImage: "arrow.up").labelStyle(.iconOnly)
            }
            .help("Move the selected queued request earlier without crossing its required result")
            .accessibilityIdentifier("move-selected-edit-earlier")
            .disabled(!canMove(-1))
            Button { if let selected { activity.move(selected, offset: 1) } } label: {
                Label("Move later in queue", systemImage: "arrow.down").labelStyle(.iconOnly)
            }
            .help("Move the selected queued request later without crossing a request that requires its result")
            .accessibilityIdentifier("move-selected-edit-later")
            .disabled(!canMove(1))
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
    }
}

/// Shows required decisions and exact attributed input beside execution and source evidence.
private struct EditingJobDetail: View {
    let job: EditingJob
    @ObservedObject var activity: EditingActivityPresentation
    @State private var isEditing = false
    @State private var instruction = ""
    @State private var dependency = ""
    @State private var update = ""
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .center) {
                    Text(job.state.label).font(.title3.weight(.semibold))
                    Spacer(minLength: 8)
                    Button("Go to chat") { activity.showOrigin(job) }
                        .controlSize(.small).accessibilityIdentifier("activity-go-to-chat")
                }
                Text(job.submittedAt.map { ConversationSession.messageTimestamp($0).detail } ?? "Time unavailable")
                    .font(.caption).foregroundStyle(.secondary)
                Text("\(job.mode.label) · \(job.run.requestedModel.modelId) · \(job.run.requestedReasoningEffort)")
                    .font(.caption).foregroundStyle(.secondary)
                Divider()
                Text("Submitted instruction").font(.subheadline.weight(.semibold))
                Text(job.instruction).textSelection(.enabled)
                Divider()
                if let required = job.requiresJobId { Text("Requires saved result from \(required.prefix(8))").font(.caption) }
                if let failure = job.diagnostic ?? job.run.error {
                    let severity: InlineNotice.Severity = switch job.state {
                    case .skipped: .information
                    case .needsClarification, .needsResubmission: .warning
                    default: .error
                    }
                    InlineNotice(message: failure, severity: severity)
                }
                AgentRunDetails(workbench: activity.workbench, run: job.run)
                if !job.run.provisionalText.isEmpty { Text(job.run.provisionalText).textSelection(.enabled) }
                if let proposalID = job.proposalId {
                    EditingProposalPreview(workbench: activity.workbench, proposalID: proposalID, state: job.state)
                    Button("Full review") { activity.showChanges(job) }
                }
                ForEach(activity.questions[job.jobId] ?? [], id: \.saved.request.requestId) { question in
                    AgentQuestionForm(session: question, stop: { activity.stop(job) })
                }
                if job.canRevise {
                    Button(job.state == .queued ? "Edit queued request" : "Revise and resubmit") {
                        instruction = job.instruction
                        dependency = job.requiresJobId.flatMap { job.prerequisiteChoices.contains($0) ? $0 : nil } ?? ""
                        isEditing = true
                    }
                    .disabled(activity.isSaving)
                    .accessibilityIdentifier("activity-revise")
                    if isEditing {
                        TextEditor(text: $instruction).frame(minHeight: 100).accessibilityLabel("Queued instruction")
                        Picker("Requires saved result", selection: $dependency) {
                            Text("No prerequisite").tag("")
                            ForEach(job.prerequisiteChoices, id: \.self) { priorID in
                                Text(activity.snapshot?.jobs.first(where: { $0.jobId == priorID }).map { String($0.instruction.prefix(50)) } ?? priorID)
                                    .tag(priorID)
                            }
                        }
                        Text("Resubmit using \(activity.snapshot?.effectiveMode.label ?? job.mode.label)").font(.caption).foregroundStyle(.secondary)
                        HStack { Button("Save revised request") { activity.revise(job, instruction: instruction, requires: dependency.isEmpty ? nil : dependency); isEditing = false }.disabled(instruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || activity.isSaving); Button("Cancel") { isEditing = false } }
                    }
                }
                if job.run.status == .running {
                    TextEditor(text: $update).frame(minHeight: 60).accessibilityLabel(job.mode == .singleWorker ? "Worker update" : "Agent update")
                    Button(job.mode == .singleWorker ? "Send update to worker" : "Send update to agent") { activity.sendUpdate(job, text: update) }
                        .disabled(update.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || activity.isSaving || activity.updateReceipts[job.jobId]?.status == .uncertain || activity.pendingUpdates[job.jobId] != nil)
                }
                if activity.pendingUpdates[job.jobId] != nil || activity.updateReceipts[job.jobId]?.status == .uncertain { Button("Check update delivery") { activity.checkUpdate(job) } }
                if let receipt = activity.updateReceipts[job.jobId] { Text("Update: \(receipt.status.label)").font(.caption); if let detail = receipt.detail { Text(detail).font(.caption) } }
                if job.mode == .singleWorker, let events = activity.snapshot?.contextEvents, !events.isEmpty {
                    DisclosureGroup("Worker context history") { ForEach(events, id: \.self) { Text($0).font(.caption).textSelection(.enabled) } }
                }
                HStack {
                    if job.state == .queued, job.mode == .sequentialSessions {
                        Button("Run now") { activity.requestRunNow(job) }
                            .disabled(!activity.canRunNow(job))
                            .help(job.requiresJobId == nil ? "Run this queued request alongside other sessions" : "Requests with a required result must stay in the queue")
                            .accessibilityIdentifier("activity-run-now")
                    }
                    if job.canRetry {
                        Button("Retry") { activity.retry(job) }
                            .disabled(activity.isSaving)
                            .help("Run this request again with its captured input")
                            .accessibilityIdentifier("activity-retry")
                    }
                    if job.run.status.isActive { Button("Stop this job") { activity.stop(job) } }
                    if job.queuePosition != nil { Button("Remove") { activity.remove(job) } }
                }
            }.frame(maxWidth: .infinity, alignment: .leading).padding(16)
        }
    }
}

/// Reads only the selected request's retained proposal; display never makes a source decision.
private struct EditingProposalPreview: View {
    let workbench: Workbench
    let proposalID: String
    let state: EditingJobState
    @State private var detail: ProposalDetail?
    @State private var failure: String?

    var body: some View {
        LazyVStack(alignment: .leading, spacing: 10) {
            Text("Changes").font(.subheadline.weight(.semibold))
            if let detail {
                Text(detail.summary.status.label).font(.caption).foregroundStyle(.secondary)
                ProposalSourceNotice(detail: detail)
                ForEach(detail.files, id: \.relativePath) { file in
                    Label(file.relativePath, systemImage: "doc.text").font(.caption).textSelection(.enabled)
                    ForEach(file.blocks, id: \.id) { block in
                        ProposalTextView(source: "", lines: block.rows.map(ProposalDiffLine.init), fontSize: 12)
                            .frame(height: min(180, max(56, CGFloat(block.rows.count) * 18 + 24)))
                    }
                    if file.blocks.isEmpty && file.beforeSource != file.afterSource {
                        DisclosureGroup("Before") {
                            ProposalTextView(source: file.beforeSource, lines: nil, fontSize: 12).frame(height: 180)
                        }
                        DisclosureGroup("After") {
                            ProposalTextView(source: file.afterSource, lines: nil, fontSize: 12).frame(height: 180)
                        }
                    }
                }
                if detail.files.isEmpty { Text("No retained file changes").font(.caption).foregroundStyle(.secondary) }
            } else if let failure { InlineNotice(message: failure) }
            else { ProgressView().controlSize(.small) }
        }
        .accessibilityIdentifier("activity-inline-changes")
        .task(id: "\(proposalID)/\(state)") {
            detail = nil; failure = nil
            do {
                let loaded = try await workbench.previewProposal(proposalId: proposalID)
                guard !Task.isCancelled else { return }
                detail = loaded
            } catch {
                guard !Task.isCancelled else { return }
                failure = WorkbenchErrorPresentation.describe(error)
            }
        }
    }
}

/// Future submission settings follow the selected mode while existing work retains its captured execution mode.
struct EditingOptionsForm: View {
    let options: EditingOptions
    let models: [AgentModel]
    var usesAppDefault = false
    var isAppSettings = false
    let selectedMode: EditingMode
    var save: (EditingOptions?) -> Void
    private func changed(policy: ConflictPolicy? = nil, fresh: Bool? = nil, model: String? = nil) -> EditingOptions {
        var value = options
        if let policy { value.conflictPolicy = policy }
        if let fresh { value.freshContext = fresh }
        if let model {
            if model.isEmpty {
                value.workerModel = nil
                value.workerReasoning = nil
            } else if let selected = models.model(for: model) {
                value.workerModel = selected.reference
                value.workerReasoning = selected.defaultReasoningEffort
            }
        }
        return value
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if !isAppSettings {
                HStack {
                    Text(usesAppDefault ? "Using app default" : "Settings for this specification").font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    if !usesAppDefault { Button("Use app default") { save(nil) }.font(.caption) }
                }
            }
            SettingsPicker("Conflict handling", selection: Binding(get: { options.conflictPolicy }, set: { save(changed(policy: $0)) }),
                           helpTitle: "Conflict handling help", helpDetails: "Applies to future requests. Clean merging preserves unambiguous independent line changes. Reconciliation permits one additional model turn for overlap and requires a compatibility decision. Automatic source application still requires each request's separate Auto-approve selection. A clean text merge does not prove that requirements agree.") {
                Text("Review changed targets").tag(ConflictPolicy.currentBehavior)
                Text("Merge independent changes").tag(ConflictPolicy.cleanMerge)
                Text("Merge and reconcile overlap").tag(ConflictPolicy.reconcileOverlap)
            }
            if selectedMode == .singleWorker {
                if !isAppSettings { Divider() }
                SettingsPicker("Worker context", selection: Binding(get: { options.freshContext }, set: { save(changed(fresh: $0)) }),
                               helpTitle: "Worker context help", helpDetails: "Compatible worker jobs may reuse a specification-owned provider session with fresh source and verified receipts. Chat history stays separate. Fresh context retains source history and job attribution. Queued requests keep their submitted choices.") {
                    Text("Automatic reuse").tag(false)
                    Text("Fresh for each job").tag(true)
                }
                if !options.freshContext {
                    SettingsPicker("Fresh context after inactivity", selection: Binding(get: { options.idleContextMinutes ?? 0 }, set: { var value = options; value.idleContextMinutes = $0 == 0 ? nil : $0; save(value) })) {
                        Text("Disabled").tag(UInt32(0))
                        Text("10 minutes").tag(UInt32(10))
                        Text("1 hour").tag(UInt32(60))
                        if let custom = options.idleContextMinutes, custom != 10 && custom != 60 { Text("\(custom) minutes").tag(custom) }
                    }
                }
                SettingsPicker("Worker model", selection: Binding(get: { options.workerModel?.selectionID ?? "" }, set: { save(changed(model: $0)) })) {
                    Text("Use app default").tag("")
                    ForEach(models, id: \.selectionID) { Text($0.displayName).tag($0.selectionID) }
                    if let saved = options.workerModel, !models.contains(where: { $0.reference == saved }) { Text("Unavailable: \(saved.modelId)").tag(saved.selectionID) }
                }
                if let model = options.workerModel, let selected = models.first(where: { $0.reference == model }) {
                    SettingsPicker("Worker reasoning", selection: Binding(get: { options.workerReasoning ?? selected.defaultReasoningEffort }, set: { var value = options; value.workerReasoning = $0; save(value) })) {
                        ForEach(selected.reasoningEfforts, id: \.self) { Text($0.capitalized).tag($0) }
                    }
                }
            }
        }
    }
}
