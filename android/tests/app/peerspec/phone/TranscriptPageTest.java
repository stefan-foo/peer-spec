package app.peerspec.phone;

public final class TranscriptPageTest {
    public static void main(String[] args) {
        TranscriptPage middle = new TranscriptPage(10, 30L, true);
        middle.record("visible");
        check(!middle.withdrew("prior", 10L), "previous page boundary");
        check(middle.withdrew("removed", 30L), "last ordinal belongs to the page");
        check(!middle.withdrew("future", 31L), "future page");
        check(!middle.withdrew("visible", 20L), "returned message");

        TranscriptPage latest = new TranscriptPage(30, 40L, false);
        latest.record("present");
        check(latest.withdrew("withdrawn tail", 41L), "new latest page ends before a cached message");
        check(!latest.withdrew("older page", 28L), "loaded earlier history");
        check(!latest.withdrew("unknown ordinal", null), "message outside known page coordinates");
        check(latest.hasUnloadedHistory(10), "gap remains between pages");
        check(!latest.hasUnloadedHistory(30), "earlier pages meet the latest page");

        TranscriptPage emptied = new TranscriptPage(0, null, false);
        check(emptied.withdrew("last message withdrawn", 1L), "empty transcript");
        check(!emptied.hasUnloadedHistory(0), "no earlier messages in an empty thread");
    }

    private static void check(boolean value, String scenario) {
        if (!value) throw new AssertionError(scenario);
    }
}
