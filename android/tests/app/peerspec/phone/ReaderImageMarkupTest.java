package app.peerspec.phone;

public final class ReaderImageMarkupTest {
    private static final String HASH = "1".repeat(64);
    public static void main(String[] args) {
        String safe = tag("images/plan&amp;notes.PNG", "spec", HASH);
        ReaderImageMarkup.Document clean = ReaderImageMarkup.prepare("<p>" + safe + "</p>", "spec");
        check(clean.assets().size() == 1, "one local preview");
        var ref = clean.assets().get(0);
        check(ref.path().equals("images/plan&notes.PNG") && ref.revision().equals(HASH), "rendered asset identity");
        check(ref.label().equals("Top & side") && clean.html().contains(ref.marker()), "alt and text anchor");
        check(ReaderImageData.localImagePath("Figure #1.png"), "literal inventory filename");
        check(ReaderImageMarkup.prepare(safe.repeat(12), "spec").assets().size() == ReaderImageMarkup.MAX_PREVIEWS,
                "bounded previews");
        for (String path : new String[]{"https://host/i.png", "//host/i.png", "/etc/i.png", "../i.png",
                "folder/../i.png", "images/./i.png", "file:///i.png", "data:image/png;base64,i.png",
                "c:\\local.png", "images\\i.png", "a.svg", "x.gif", "image.png?x", "bad\ni.png"}) {
            check(ReaderImageMarkup.prepare(tag(path, "spec", HASH), "spec").assets().isEmpty(), path);
        }
        for (String html : new String[]{tag("image.png", "other", HASH), tag("image.png", "spec", "123"),
                safe.replace(" alt=", " src=\"https://host/i.png\" alt="), "<img src=\"file:///i.png\">",
                "<!-- " + safe + " -->", "<p title='" + safe + "'>body</p>", "&lt;img src=x&gt;"}) {
            check(ReaderImageMarkup.prepare(html, "spec").assets().isEmpty(), "untrusted markup");
        }
        String missing = ReaderImageMarkup.prepare("<img alt=\"Map\" title=\"Image unavailable; see source\">",
                "spec").html();
        check(missing.contains("Map") && missing.contains("unavailable"), "missing image remains labelled");
    }

    private static String tag(String path, String spec, String revision) {
        return "<img data-ps-asset=\"" + path + "\" data-ps-asset-spec=\"" + spec
                + "\" data-ps-asset-revision=\"" + revision + "\" alt=\"Top &amp; side\" title=\"View\">";
    }
    private static void check(boolean condition, String message) {
        if (!condition) throw new AssertionError(message);
    }
}
