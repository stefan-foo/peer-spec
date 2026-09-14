import SwiftUI

/// Renders one shared draft; choosing an option or editing text cannot submit it.
struct AgentQuestionForm: View {
    @ObservedObject var session: AgentQuestionSession
    let stop: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Label(session.isLive ? "Answer to continue" : "Retained question", systemImage: "questionmark.bubble")
                .font(.subheadline.weight(.medium))
            ForEach(session.saved.request.questions, id: \.id) { question in
                VStack(alignment: .leading, spacing: 6) {
                    Text(question.question).textSelection(.enabled)
                    if !question.options.isEmpty {
                        Picker("Answer", selection: Binding(
                            get: {
                                let values = session.values[question.id] ?? []
                                guard values.count == 1, let text = values.first,
                                      question.options.contains(where: { $0.label == text }) else { return "" }
                                return text
                            },
                            set: { if !$0.isEmpty { session.selectOption(questionID: question.id, text: $0) } }
                        )) {
                            Text("Choose or write below…").tag("")
                            ForEach(question.options, id: \.label) { option in
                                Text(option.label).tag(option.label).help(option.description)
                            }
                        }
                        .labelsHidden()
                        .disabled(!session.canEdit)
                    }
                    ForEach(0..<max(1, session.values[question.id]?.count ?? 0), id: \.self) { index in
                        TextField("Your answer", text: Binding(
                            get: {
                                guard let values = session.values[question.id], values.indices.contains(index) else { return "" }
                                return values[index]
                            },
                            set: { session.setAnswer(questionID: question.id, index: index, text: $0) }
                        ), axis: .vertical)
                        .lineLimit(1...4)
                        .disabled(!session.canEdit)
                    }
                }
            }
            HStack {
                if session.saved.submitted {
                    Text("Submitted").font(.caption).foregroundStyle(.secondary)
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
                    Button { session.submit() } label: {
                        Label("Send answers", systemImage: "arrow.up").labelStyle(.iconOnly)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(!session.canSubmit)
                    .help("Send these saved answers to the current question")
                }
            }
            if let failure = session.failure {
                Text(failure).font(.caption).foregroundStyle(.red).textSelection(.enabled)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 8))
    }
}
