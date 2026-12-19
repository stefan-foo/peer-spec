package app.peerspec.phone;

public final class PhoneTextTest {
    public static void main(String[] args) {
        String prompt = "Check this rule.";
        String selected = "First line\r\nSecond line";
        String body = PhoneText.messageBody(prompt, selected);
        if (!body.equals("> First line\n> Second line\n\n" + prompt)
                || !PhoneText.messageBody(prompt, null).equals(prompt)) {
            throw new AssertionError("Quote the passage once and keep the prompt separate");
        }
        String payload = ComposerModelChoice.retryPayload("explain", body, null, null, null);
        if (!payload.equals(ComposerModelChoice.retryPayload("explain",
                PhoneText.messageBody(prompt, selected), null, null, null))
                || payload.equals(ComposerModelChoice.retryPayload("explain", prompt, null, null, null))) {
            throw new AssertionError("Keep the retry identity only while the quote is unchanged");
        }
        String atLimit = "Ћ".repeat(16 * 1024);
        if (PhoneText.messageError(atLimit) != null || PhoneText.messageError(atLimit + "A") == null
                || PhoneText.messageError(PhoneText.messageBody(prompt, atLimit)) == null) {
            throw new AssertionError("Use the desktop UTF-8 byte limit, including for Serbian");
        }
        if (PhoneText.messageError("Здраво!\n\tNote 📝") != null || PendingQuestion.validAnswerText(atLimit)) {
            throw new AssertionError("Messages and question answers have different limits");
        }
        for (String input : new String[]{"a\u202Eb", "abc\uD800", "a\u0000b", "a\u200Bb"}) {
            if (PhoneText.messageError(input) == null || PendingQuestion.validAnswerText(input)) {
                throw new AssertionError("Reject malformed text and unsupported formatting before submission");
            }
        }
    }
}
