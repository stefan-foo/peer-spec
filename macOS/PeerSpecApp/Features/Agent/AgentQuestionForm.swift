import SwiftUI

/// Renders one shared draft with its full question visible or scrollable; editing never submits it.
struct AgentQuestionForm: View {
    @ObservedObject var session: AgentQuestionSession
    let stop: () -> Void
    private var questionIndex: Int { session.questionIndex }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(session.isLive ? (session.saved.request.isBlocking ? "Answer to continue" : (session.saved.request.isAsyncMessage ? "Answer when ready · agent is continuing" : "Answer requested")) : "Retained question", systemImage: "questionmark.bubble")
                .font(.subheadline.weight(.medium))
            if session.saved.request.questions.indices.contains(questionIndex) {
                let question = session.saved.request.questions[questionIndex]
                HStack {
                    Button { session.previousQuestion() } label: {
                        Label("Previous", systemImage: "arrow.left")
                    }
                    .disabled(questionIndex == 0)
                    Spacer()
                    Text("Question \(questionIndex + 1) of \(session.saved.request.questions.count)")
                        .font(.caption).foregroundStyle(.secondary)
                    Spacer()
                    Button { session.nextQuestion() } label: {
                        HStack { Text("Next"); Image(systemName: "arrow.right") }
                    }
                    .disabled(questionIndex + 1 >= session.saved.request.questions.count)
                }
                .controlSize(.small)
                // Give ordinary questions their full height; scroll only when the editor cannot fit them.
                ViewThatFits(in: .vertical) {
                    questionContent(for: question)
                    ScrollView {
                        questionContent(for: question)
                    }
                    .frame(maxHeight: 320)
                }
                .id(question.id)
            }
            HStack {
                if let deliveryLabel = session.deliveryLabel {
                    Text(deliveryLabel).font(.caption).foregroundStyle(.secondary)
                }
                if session.failure != nil {
                    Button { session.retrySave() } label: {
                        Label("Retry save", systemImage: "arrow.clockwise").labelStyle(.iconOnly)
                    }
                    .help("Retry saving these answers")
                }
                Spacer()
                if session.isLive {
                    Button(action: stop) {
                        Label("Stop Codex", systemImage: "stop.fill").labelStyle(.iconOnly)
                    }
                    .help("Stop the active Codex turn")
                }
                if session.canEdit {
                    Button { session.submit() } label: {
                        Label(session.postsWithoutAgent ? "Post answers" : "Send answers", systemImage: "arrow.up")
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(!session.canSubmit)
                    .help(session.postsWithoutAgent ? "Post these answers as a comment. This does not start the agent." : "Send these saved answers to the current question")
                }
            }
            if let failure = session.failure {
                Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .layoutPriority(1)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
    }

    private func questionContent(for question: AgentQuestion) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            if !question.header.isEmpty {
                Text(question.header).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            }
            Text(question.question)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            ForEach(question.options, id: \.label) { option in
                Button {
                    session.selectOption(questionID: question.id, text: option.label)
                    session.advanceAnsweredQuestion()
                } label: {
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: session.values[question.id] == [option.label] ? "largecircle.fill.circle" : "circle")
                        VStack(alignment: .leading, spacing: 3) {
                            Text(option.label).fontWeight(.medium)
                            Text(option.description)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        Spacer(minLength: 0)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(6)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(!session.canEdit)
            }
            if question.isOther || question.options.isEmpty {
                ForEach(0..<max(1, session.values[question.id]?.count ?? 0), id: \.self) { index in
                    TextField(question.options.isEmpty ? "Your answer" : "Other answer", text: Binding(
                        get: {
                            guard let values = session.values[question.id], values.indices.contains(index) else { return "" }
                            return values[index]
                        },
                        set: { session.setAnswer(questionID: question.id, index: index, text: $0) }
                    ))
                    .onSubmit { session.advanceAnsweredQuestion() }
                    .disabled(!session.canEdit)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .fixedSize(horizontal: false, vertical: true)
    }
}
