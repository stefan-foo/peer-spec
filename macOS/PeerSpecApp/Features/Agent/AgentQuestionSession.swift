import SwiftUI

/// Main-actor draft shared by every presentation of one run/request. Only explicit submit delivers answers.
@MainActor
final class AgentQuestionSession: ObservableObject {
    private let workbench: Workbench
    @Published private(set) var saved: AgentQuestionDraft
    @Published private(set) var values: [String: [String]]
    @Published private(set) var isLive = false
    @Published private(set) var isSaving = false
    @Published private(set) var isSubmitting = false
    @Published private(set) var isClosing = false
    @Published private(set) var failure: String?
    @Published private(set) var questionIndex = 0
    private var saveTask: Task<Void, Never>?
    private var submissionTask: Task<Void, Never>?

    init(workbench: Workbench, draft: AgentQuestionDraft, run: AgentRun) {
        self.workbench = workbench
        saved = draft
        values = Dictionary(uniqueKeysWithValues: draft.answers.map { ($0.questionId, $0.answers) })
        isLive = draft.isLive
        update(run: run)
    }

    var hasUnsavedInput: Bool {
        values != Dictionary(uniqueKeysWithValues: saved.answers.map { ($0.questionId, $0.answers) })
    }
    /// Retained drafts are not pending prompts once answered, resolved, timed out or their run ends.
    var showsQuestionForm: Bool { isLive && !saved.submitted }
    var canEdit: Bool { (isLive || saved.request.isAsyncMessage) && !saved.submitted && !isSubmitting && !isClosing }
    var postsWithoutAgent: Bool { saved.request.isAsyncMessage && !isLive }
    var deliveryLabel: String? {
        switch saved.delivery {
        case .queued: return "Answers queued"
        case .delivered: return "Answers delivered"
        case .uncertain: return "Delivery uncertain · answers retained"
        case .posted: return "Answers posted · use Ask agent on the comment to continue"
        case nil: return nil
        }
    }
    var canSubmit: Bool {
        canEdit && saved.request.questions.allSatisfy { question in
            guard let answers = values[question.id], !answers.isEmpty else { return false }
            return answers.allSatisfy { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
        }
    }

    func update(run: AgentRun) {
        isLive = isLive && run.runId == saved.runId && run.status.isActive
    }

    /// Refreshes provider liveness without overwriting an in-flight local edit or save.
    func refresh(draft: AgentQuestionDraft, run: AgentRun) {
        if !hasUnsavedInput && !isSaving && !isSubmitting {
            saved = draft
            values = Dictionary(uniqueKeysWithValues: draft.answers.map { ($0.questionId, $0.answers) })
        }
        isLive = run.runId == draft.runId && run.status.isActive && draft.isLive
    }

    func setAnswer(questionID: String, index: Int = 0, text: String) {
        guard canEdit, saved.request.questions.contains(where: { $0.id == questionID }) else { return }
        var answers = values[questionID] ?? []
        if answers.isEmpty { answers = [""] }
        guard answers.indices.contains(index) else { return }
        answers[index] = text
        values[questionID] = answers
        scheduleSave()
    }

    func selectOption(questionID: String, text: String) {
        guard canEdit, saved.request.questions.contains(where: { $0.id == questionID }) else { return }
        values[questionID] = [text]
        scheduleSave()
    }

    func previousQuestion() {
        guard questionIndex > 0 else { return }
        questionIndex -= 1
    }

    func nextQuestion() {
        guard questionIndex + 1 < saved.request.questions.count else { return }
        questionIndex += 1
    }

    /// Enter advances only a nonempty answer, without delivering the request.
    func advanceAnsweredQuestion() {
        guard canEdit, saved.request.questions.indices.contains(questionIndex),
              let answers = values[saved.request.questions[questionIndex].id], !answers.isEmpty,
              answers.allSatisfy({ !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) else { return }
        nextQuestion()
    }

    func retrySave() { scheduleSave() }
    func beginClosing() { isClosing = true }
    func cancelClose() { isClosing = false }

    /// Flushes even after provider interruption; unsent text remains useful retained input.
    func prepareToClose() async -> Bool {
        isClosing = true
        await submissionTask?.value
        await saveTask?.value
        await persistInput()
        return !hasUnsavedInput
    }

    func submit() {
        guard canSubmit else { return }
        isSubmitting = true
        submissionTask = Task {
            defer { isSubmitting = false; submissionTask = nil }
            await saveTask?.value
            await persistInput()
            guard !hasUnsavedInput else { return }
            guard isLive || saved.request.isAsyncMessage else {
                failure = "This question is no longer live. Your draft is retained."
                return
            }
            do {
                try await workbench.answerAgentQuestions(runId: saved.runId,
                    requestId: saved.request.requestId, expectedDraftRevision: saved.revision)
                saved = try await workbench.readAgentQuestionDraft(runId: saved.runId, requestId: saved.request.requestId)
                failure = nil
            } catch { failure = WorkbenchErrorPresentation.describe(error) }
        }
    }

    private func scheduleSave() {
        guard saveTask == nil, hasUnsavedInput else { return }
        isSaving = true
        saveTask = Task {
            defer { isSaving = false; saveTask = nil }
            do { try await Task.sleep(for: .milliseconds(150)) }
            catch is CancellationError { return }
            catch { failure = WorkbenchErrorPresentation.describe(error); return }
            await persistInput()
        }
    }

    private func persistInput() async {
        while hasUnsavedInput {
            let captured = values
            let revision = saved.revision
            let answers = captured.sorted { $0.key < $1.key }.map {
                AgentAnswer(questionId: $0.key, answers: $0.value)
            }
            do {
                saved = try await workbench.saveAgentQuestionDraft(runId: saved.runId,
                    requestId: saved.request.requestId, expectedRevision: revision, answers: answers)
                failure = nil
            } catch {
                let saveFailure = WorkbenchErrorPresentation.describe(error)
                do {
                    let current = try await workbench.readAgentQuestionDraft(runId: saved.runId,
                                                                           requestId: saved.request.requestId)
                    if current.revision == revision + 1,
                       Dictionary(uniqueKeysWithValues: current.answers.map { ($0.questionId, $0.answers) }) == captured {
                        saved = current
                        failure = nil
                        continue
                    }
                    failure = "Answers not saved: \(saveFailure). Your input is retained."
                } catch {
                    failure = "Answer save could not be reconciled: \(WorkbenchErrorPresentation.describe(error)). Your input is retained."
                }
                return
            }
        }
    }
}
