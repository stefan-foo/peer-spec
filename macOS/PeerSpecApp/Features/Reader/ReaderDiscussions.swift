import AppKit
import Foundation

/// Presentation request tied to the exact current revision verified when locating a discussion.
struct SourceRevealRequest: Equatable {
    let id = UUID()
    let relativePath: String
    let revision: String
    let startUtf8: UInt64
    let endUtf8: UInt64

    func range(in source: String) -> NSRange? {
        guard let start = Int(exactly: startUtf8), let end = Int(exactly: endUtf8),
              start >= 0, end > start, end <= source.utf8.count else { return nil }
        let bytes = source.utf8
        guard let lower = String.Index(bytes.index(bytes.startIndex, offsetBy: start), within: source),
              let upper = String.Index(bytes.index(bytes.startIndex, offsetBy: end), within: source) else { return nil }
        return NSRange(lower..<upper, in: source)
    }
}

/// Coordinates reader intents with the shared discussion workspace; Rust verifies all source evidence.
extension WorkbenchViewModel {
    /// Opens the shared rail editor only for an attachment verified against the currently displayed source.
    /// Opening preserves the reading position; only an explicit reveal request scrolls to its passage.
    /// A repeated plain activation can dismiss the rail editor; explicit reveal always opens it.
    func openInlineChatRailDiscussion(_ draftID: String, snapshot: DocumentSnapshot,
                                      reveal: Bool = false, toggleIfOpen: Bool = false) {
        guard selectedSpecification?.id == snapshot.specificationId,
              selectedDocumentPath == snapshot.relativePath,
              documentSnapshot?.revision == snapshot.revision,
              let session = conversations?.sessions[draftID],
              session.saved.scope == .inline,
              session.saved.specificationId == snapshot.specificationId,
              let anchor = session.anchor,
              case let .attached(path, revision, start, end) = anchor.attachment,
              path == snapshot.relativePath, revision == snapshot.revision,
              start < end, end <= UInt64(snapshot.source.utf8.count) else { return }
        if toggleIfOpen && !reveal && inlineChatRailDiscussionID == draftID && focusedDiscussionID == draftID {
            dismissFocusedDiscussion()
            return
        }
        inlineChatRailDiscussionID = draftID
        isInlineChatRailExpanded = true
        discussionRevealID = nil
        focusDiscussion(specificationID: snapshot.specificationId, draftID: draftID)
        guard reveal else { return }
        if readerMode == .read {
            discussionRevealID = UUID()
        } else {
            sourceReveal = SourceRevealRequest(relativePath: path, revision: revision,
                                              startUtf8: start, endUtf8: end)
        }
    }

    /// The discussion browser navigates to the existing source thread instead of duplicating its editor.
    /// Unattached threads stay in the browser so their original evidence and reattachment remain accessible.
    func openInlineDiscussion(_ session: ConversationSession) async {
        let specificationID = session.saved.specificationId
        let generation = documentGeneration
        guard session.saved.scope == .inline, selectedSpecification?.id == specificationID else { return }
        let loadedAnchor = await session.loadAnchor()
        guard documentGeneration == generation,
              selectedSpecification?.id == specificationID,
              conversations?.selectedDraftIDs[specificationID] == session.id else { return }
        guard loadedAnchor, let anchor = session.anchor,
              case let .attached(path, _, _, _) = anchor.attachment else {
            isChatVisible = true
            return
        }
        selectDocument(path: path)
        setReaderMode(.read)
        focusDiscussion(specificationID: specificationID, draftID: session.id)
        discussionRevealID = UUID()
        if case let .attached(path, revision, start, end) = anchor.attachment {
            sourceReveal = SourceRevealRequest(relativePath: path, revision: revision, startUtf8: start, endUtf8: end)
        }
        isChatVisible = false
    }

    func startSourceDiscussion(
        snapshot: DocumentSnapshot,
        range: NSRange,
        kind: DiscussionAnchorKind = .passage,
        geometry: RenderedDiscussionGeometry? = nil
    ) {
        guard range.location != NSNotFound, range.length > 0, !isStartingInlineDiscussion else { return }
        let generation = documentGeneration
        isStartingInlineDiscussion = true
        Task {
            defer { isStartingInlineDiscussion = false }
            await createSourceDiscussion(snapshot: snapshot, range: range, kind: kind,
                                         geometry: geometry, generation: generation)
        }
    }

    func startRenderedDiscussion(
        snapshot: DocumentSnapshot,
        selection: RenderedSelection,
        geometry: RenderedDiscussionGeometry?,
        generation: UInt64
    ) {
        guard generation == documentGeneration, !isStartingInlineDiscussion, let workbench else { return }
        isStartingInlineDiscussion = true
        Task {
            defer { isStartingInlineDiscussion = false }
            do {
                let source = try await workbench.resolveRenderedSelection(
                    specificationId: snapshot.specificationId, relativePath: snapshot.relativePath,
                    expectedRevision: snapshot.revision, selection: selection
                )
                guard generation == documentGeneration,
                      let start = Int(exactly: source.startUtf16), let end = Int(exactly: source.endUtf16), end > start else { return }
                await createSourceDiscussion(snapshot: snapshot, range: NSRange(location: start, length: end - start),
                                             kind: source.kind == .diagram ? .wholeDiagram : .passage,
                                             geometry: geometry, generation: generation)
            } catch {
                guard generation == documentGeneration, !Task.isCancelled else { return }
                alert = WorkbenchAlert(title: "Selection unavailable", message: WorkbenchErrorPresentation.describe(error))
            }
        }
    }

    /// Validates the failed block against the current saved diagram before starting a reviewed agent request.
    func repairRenderedDiagram(snapshot: DocumentSnapshot, span: UInt32, error: String, generation: UInt64) {
        guard generation == documentGeneration, !isStartingInlineDiscussion,
              discussionToReattach == nil, let workbench, let conversations else { return }
        let repairKey = DiagramRepairKey(
            document: DocumentKey(specificationID: snapshot.specificationId, relativePath: snapshot.relativePath),
            revision: snapshot.revision, span: span
        )
        if let draftID = diagramRepairDrafts[repairKey], conversations.sessions[draftID] != nil {
            focusDiscussion(specificationID: snapshot.specificationId, draftID: draftID)
            return
        }
        diagramRepairDrafts.removeValue(forKey: repairKey)
        isStartingInlineDiscussion = true
        Task {
            defer { isStartingInlineDiscussion = false }
            do {
                guard let model = try await workbench.diagramRepairDefaults() else {
                    alert = WorkbenchAlert(title: "Choose a diagram repair model",
                                           message: "Set the model and reasoning in Settings → Diagram repair, then try again.")
                    return
                }
                guard conversations.agentSettings.canAsk(selection: model) else {
                    alert = WorkbenchAlert(title: "Diagram repair model unavailable",
                                           message: "Refresh models or choose an available model in Settings → Diagram repair.")
                    return
                }
                let selection = RenderedSelection(startSpan: span, startOffset: 0, endSpan: span, endOffset: 0)
                let source = try await workbench.resolveRenderedSelection(
                    specificationId: snapshot.specificationId, relativePath: snapshot.relativePath,
                    expectedRevision: snapshot.revision, selection: selection
                )
                guard source.kind == .diagram,
                      generation == documentGeneration,
                      selectedDocumentPath == snapshot.relativePath,
                      selectedSpecification?.id == snapshot.specificationId,
                      let start = Int(exactly: source.startUtf16),
                      let end = Int(exactly: source.endUtf16), end > start else { return }
                let range = NSRange(location: start, length: end - start)
                guard let draftID = await conversations.newDiscussion(snapshot: snapshot, range: range,
                                                                      kind: .wholeDiagram),
                      let session = conversations.sessions[draftID] else {
                    alert = WorkbenchAlert(title: "Diagram repair unavailable",
                                           message: conversations.failure ?? "The diagram discussion could not be created.")
                    return
                }
                guard generation == documentGeneration else { return }
                diagramRepairDrafts[repairKey] = draftID
                focusDiscussion(specificationID: snapshot.specificationId, draftID: draftID)
                guard session.requestDiagramRepair(error: error, model: model) else {
                    alert = WorkbenchAlert(title: "Diagram repair unavailable",
                                           message: "The agent request could not start. Your diagram discussion is still available.")
                    return
                }
            } catch {
                guard generation == documentGeneration, !Task.isCancelled else { return }
                alert = WorkbenchAlert(title: "Diagram repair unavailable",
                                       message: WorkbenchErrorPresentation.describe(error))
            }
        }
    }

    /// Retains an admitted draft through navigation, but focuses it only in its originating reader generation.
    private func createSourceDiscussion(snapshot: DocumentSnapshot, range: NSRange,
                                        kind: DiscussionAnchorKind, geometry: RenderedDiscussionGeometry?,
                                        generation: UInt64) async {
        guard generation == documentGeneration, let conversations else { return }
        let specificationID = snapshot.specificationId
        if let reattachment = discussionToReattach {
            guard reattachment.saved.specificationId == specificationID else {
                alert = WorkbenchAlert(title: "Choose the original specification", message: "A discussion can only be reattached within its own specification.")
                return
            }
            if await reattachment.reattach(snapshot: snapshot, range: range, kind: kind) {
                if discussionToReattach === reattachment { discussionToReattach = nil }
                guard generation == documentGeneration else { return }
                focusDiscussion(specificationID: specificationID, draftID: reattachment.id, geometry: geometry)
                reattachment.focusComposer()
            }
            return
        }
        if let draftID = await conversations.newDiscussion(snapshot: snapshot, range: range, kind: kind) {
            await conversations.sessions[draftID]?.loadAnchor()
            guard generation == documentGeneration else { return }
            focusDiscussion(specificationID: specificationID, draftID: draftID, geometry: geometry)
            conversations.sessions[draftID]?.focusComposer()
        } else if let failure = conversations.failure {
            guard generation == documentGeneration, !Task.isCancelled else { return }
            alert = WorkbenchAlert(title: "Discussion not created", message: failure)
        }
    }

    func beginReattachingDiscussion(_ session: ConversationSession) {
        guard session.saved.scope == .inline, session.saved.conversationId != nil else { return }
        discussionToReattach = session
        select(.specification(session.saved.specificationId))
        focusDiscussion(specificationID: session.saved.specificationId, draftID: session.id)
    }

    /// Reopens a marker only after its app-owned identifier, current revision and verified attachment agree.
    func openDiscussionMarker(
        markerID: String,
        marker: RenderedDiscussionMarker,
        snapshot: DocumentSnapshot,
        geometry: RenderedDiscussionGeometry?,
        generation: UInt64
    ) {
        guard generation == documentGeneration,
              marker.id == markerID,
              marker.spanIndex < snapshot.sourceSpans.count,
              let conversations,
              let session = conversations.sessions[markerID],
              session.saved.scope == .inline,
              session.saved.specificationId == snapshot.specificationId else { return }
        if focusedDiscussion?.id == markerID {
            dismissFocusedDiscussion()
            return
        }
        inlineDiscussionNavigationGeneration &+= 1
        let navigationGeneration = inlineDiscussionNavigationGeneration
        let sourceSpan = snapshot.sourceSpans[marker.spanIndex]
        Task {
            await session.loadAnchor()
            guard generation == documentGeneration,
                  navigationGeneration == inlineDiscussionNavigationGeneration,
                  let anchor = session.anchor,
                  case let .attached(path, revision, start, end) = anchor.attachment,
                  path == snapshot.relativePath,
                  revision == snapshot.revision,
                  start < end,
                  sourceSpan.startUtf8 < end,
                  start < sourceSpan.endUtf8 else { return }
            focusDiscussion(specificationID: snapshot.specificationId, draftID: session.id, geometry: geometry)
        }
    }

    /// Switches within the open block using attachment evidence already verified for this reader revision.
    func selectInlineDiscussionTab(
        markerID: String,
        markers: [RenderedDiscussionMarker],
        snapshot: DocumentSnapshot,
        generation: UInt64
    ) {
        guard generation == documentGeneration,
              selectedSpecification?.id == snapshot.specificationId,
              let focusedDiscussionID,
              let current = markers.first(where: { $0.id == focusedDiscussionID }),
              let selected = markers.first(where: { $0.id == markerID }),
              current.spanIndex == selected.spanIndex,
              selected.spanIndex < snapshot.sourceSpans.count,
              let session = conversations?.sessions[markerID],
              session.saved.scope == .inline,
              session.saved.specificationId == snapshot.specificationId,
              let anchor = session.anchor,
              case let .attached(path, revision, start, end) = anchor.attachment,
              path == snapshot.relativePath,
              revision == snapshot.revision,
              start < end else { return }
        let span = snapshot.sourceSpans[selected.spanIndex]
        guard span.startUtf8 < end, start < span.endUtf8 else { return }
        focusDiscussion(specificationID: snapshot.specificationId, draftID: markerID,
                        refreshMessages: false)
    }

    func revealDiscussionAnchor(_ anchor: DiscussionAnchor) {
        guard case let .attached(path, revision, start, end) = anchor.attachment,
              selectedSpecification != nil else { return }
        selectDocument(path: path)
        setReaderMode(.source)
        sourceReveal = SourceRevealRequest(relativePath: path, revision: revision, startUtf8: start, endUtf8: end)
    }
}
