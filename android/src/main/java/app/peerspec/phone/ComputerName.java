package app.peerspec.phone;

import java.nio.charset.StandardCharsets;
import java.util.regex.Pattern;

/** A device label for display only. Addresses and unsafe labels are treated as unnamed. */
final class ComputerName {
    private static final Pattern IPV4_TEXT = Pattern.compile("(?:[0-9]{1,3}\\.){3}[0-9]{1,3}");

    private ComputerName() {}

    static String from(String raw) {
        if (raw == null || raw.isEmpty() || raw.length() > 63 || !raw.equals(raw.trim())
                || raw.getBytes(StandardCharsets.UTF_8).length > 63 || IPV4_TEXT.matcher(raw).find()) return null;
        if (!raw.codePoints().anyMatch(Character::isLetterOrDigit)) return null;
        return raw.codePoints().allMatch(c -> Character.isLetterOrDigit(c) || c == ' ' || c == '-'
                || c == '.' || c == '_' || c == '(' || c == ')') ? raw : null;
    }
}
