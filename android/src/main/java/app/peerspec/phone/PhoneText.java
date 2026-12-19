package app.peerspec.phone;

import java.nio.charset.StandardCharsets;

/** Phone message and answer constraints shared with the desktop phone API. */
final class PhoneText {
    private PhoneText() {}

    /** Format the selected passage only for delivery, before validation and retry identification. */
    static String messageBody(String prompt, String passage) {
        if (passage == null) return prompt;
        String lines = passage.replace("\r\n", "\n").replace('\r', '\n');
        return "> " + lines.replace("\n", "\n> ") + "\n\n" + prompt;
    }

    static String messageError(String text) {
        if (utf8Bytes(text) > 32 * 1024) return "Message too long. Split it into shorter messages (32 KiB each).";
        if (!supported(text)) return "This message contains unsupported characters. Check pasted text and try again.";
        return null;
    }

    static boolean supported(String value) {
        for (int offset = 0; offset < value.length();) {
            int codePoint = value.codePointAt(offset);
            if (codePoint >= 0xD800 && codePoint <= 0xDFFF) return false;
            if (Character.isISOControl(codePoint) && codePoint != '\t' && codePoint != '\n' && codePoint != '\r') {
                return false;
            }
            if (isDisplaySpoofControl(codePoint)) return false;
            offset += Character.charCount(codePoint);
        }
        return true;
    }

    static int utf8Bytes(String value) {
        return value.getBytes(StandardCharsets.UTF_8).length;
    }

    private static boolean isDisplaySpoofControl(int codePoint) {
        return codePoint == 0x00AD
                || codePoint >= 0x0600 && codePoint <= 0x0605
                || codePoint == 0x061C
                || codePoint == 0x06DD
                || codePoint == 0x070F
                || codePoint >= 0x0890 && codePoint <= 0x0891
                || codePoint == 0x180E
                || codePoint >= 0x200B && codePoint <= 0x200F
                || codePoint >= 0x202A && codePoint <= 0x202E
                || codePoint == 0x2028
                || codePoint == 0x2029
                || codePoint >= 0x2060 && codePoint <= 0x2064
                || codePoint >= 0x2066 && codePoint <= 0x206F
                || codePoint == 0xFEFF
                || codePoint >= 0xFFF9 && codePoint <= 0xFFFB
                || codePoint == 0xE0001
                || codePoint >= 0xE0020 && codePoint <= 0xE007F;
    }
}
