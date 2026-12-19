package app.peerspec.phone;

/** Keeps spoken words separated from adjoining words when inserted in an editable draft. */
final class DictatedText {
    private DictatedText() {}

    static String atSelection(String draft, int start, int end, String words) {
        String text = words.trim();
        if (text.isEmpty()) return "";
        boolean before = start > 0 && endsWordOrSentence(draft.codePointBefore(start))
                && Character.isLetterOrDigit(text.codePointAt(0));
        boolean after = end < draft.length() && Character.isLetterOrDigit(draft.codePointAt(end))
                && endsWordOrSentence(text.codePointBefore(text.length()));
        return (before ? " " : "") + text + (after ? " " : "");
    }

    private static boolean endsWordOrSentence(int codePoint) {
        return Character.isLetterOrDigit(codePoint) || codePoint == '.' || codePoint == '?' || codePoint == '!';
    }
}
