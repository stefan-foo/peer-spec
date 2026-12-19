package app.peerspec.phone;

public final class PhoneTextTest {
    public static void main(String[] args) {
        String atLimit = "Ћ".repeat(16 * 1024);
        if (PhoneText.messageError(atLimit) != null || PhoneText.messageError(atLimit + "A") == null) {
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
