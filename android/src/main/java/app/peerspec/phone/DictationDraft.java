package app.peerspec.phone;

/** Pure incremental replacement state for one editable dictation session. */
final class DictationDraft {
    record Result(int start, int end, String replacement, String document, boolean hasWords) { }

    private final String original;
    private final int replaceStart;
    private final int originalEnd;
    private int renderedEnd;
    private String renderedDocument;
    private boolean renderedWords;
    private boolean active = true;

    DictationDraft(String original, int replaceStart, int replaceEnd) {
        this.original = original;
        this.replaceStart = replaceStart;
        this.originalEnd = replaceEnd;
        this.renderedEnd = replaceEnd;
        this.renderedDocument = original;
    }

    /** Returns the next range replacement, or {@code null} when a callback is stale. */
    Result apply(String current, String words) {
        if (!active
                || !renderedDocument.equals(current)
                || replaceStart < 0
                || renderedEnd < replaceStart
                || renderedEnd > current.length()
                || originalEnd < replaceStart
                || originalEnd > original.length()) {
            return null;
        }
        int previousEnd = renderedEnd;
        String replacement = DictatedText.atSelection(original, replaceStart, originalEnd, words);
        String next = current.substring(0, replaceStart)
                + replacement
                + current.substring(previousEnd);
        int nextEnd = replaceStart + replacement.length();
        renderedEnd = nextEnd;
        renderedDocument = next;
        renderedWords = !words.trim().isEmpty();
        return new Result(replaceStart, previousEnd, replacement, next, renderedWords);
    }

    boolean renderedWords() {
        return renderedWords;
    }

    /** Discard only words still owned by this session, restoring the original selection. */
    Result discard(String current) {
        if (!active || !renderedDocument.equals(current)) return null;
        active = false;
        return new Result(replaceStart, renderedEnd, original.substring(replaceStart, originalEnd),
                original, false);
    }

    void invalidate() {
        active = false;
    }
}
