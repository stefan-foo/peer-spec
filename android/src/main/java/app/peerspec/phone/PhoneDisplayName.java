package app.peerspec.phone;

import java.nio.charset.StandardCharsets;

/** Chooses the human-readable label for a paired phone. Its certificate identifies the device. */
final class PhoneDisplayName {
    private PhoneDisplayName() {}

    static String forPairing(String configured, String model) {
        for (String candidate : new String[]{configured, model}) {
            if (candidate == null) continue;
            String name = candidate.trim();
            if (name.isEmpty() || name.getBytes(StandardCharsets.UTF_8).length > 128) continue;
            if (!Character.isSpaceChar(name.codePointAt(0))
                    && !Character.isSpaceChar(name.codePointBefore(name.length()))
                    && name.codePoints().noneMatch(PhoneDisplayName::unsafeForDisplay)) {
                return name;
            }
        }
        return "Android phone";
    }

    private static boolean unsafeForDisplay(int c) {
        return switch (Character.getType(c)) {
            case Character.CONTROL, Character.FORMAT, Character.LINE_SEPARATOR,
                    Character.PARAGRAPH_SEPARATOR, Character.SURROGATE, Character.UNASSIGNED -> true;
            default -> false;
        };
    }
}
