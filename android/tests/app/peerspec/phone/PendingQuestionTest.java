package app.peerspec.phone;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

public final class PendingQuestionTest {
    public static void main(String[] args) {
        PendingQuestion.Item choice = new PendingQuestion.Item(
                "scope", "Scope", "Which scope should I use?", false,
                Collections.singletonList(new PendingQuestion.Option("This specification", "")));
        PendingQuestion.Item explanation = new PendingQuestion.Item(
                "details", "Details", "Anything else?", true, Collections.emptyList());
        PendingQuestion pending = new PendingQuestion(
                "run-1", "request-1", 3, Arrays.asList(choice, explanation));

        check(pending.isSameRequest("run-1", "request-1", 3), "request identity is retained");
        pending.choose(choice, "This specification");
        pending.setOther(explanation, "Keep the answer concise.");
        check(pending.canSubmit(), "complete ordinary answers can be submitted");
        check(pending.answers().size() == 2, "answers preserve question order");
        check(!PendingQuestion.validAnswerText("bad\u0000answer"), "controls are rejected");
        check(!PendingQuestion.validAnswerText("x".repeat(PendingQuestion.MAX_ANSWER_BYTES + 1)),
                "one answer is capped");
        check(!pending.isSameRequest("run-2", "request-1", 3), "run scope cannot be swapped");
    }

    private static void check(boolean value, String scenario) {
        if (!value) throw new AssertionError(scenario);
    }
}
