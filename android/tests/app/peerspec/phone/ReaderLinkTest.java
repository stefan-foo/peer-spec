package app.peerspec.phone;

import org.jsoup.Jsoup;

public final class ReaderLinkTest {
    public static void main(String[] args) {
        check(link("data-ps-doc='notes/A &amp; B.md' data-ps-doc-fragment='md-review'"),
                new ReaderLink("notes/A & B.md", "md-review", null));
        check(link("href='#md-%C3%A9tape'"), new ReaderLink(null, "md-étape", null));
        check(link("data-ps-external='https://example.org/a?x=1&amp;y=2'"),
                new ReaderLink(null, "", "https://example.org/a?x=1&y=2"));
        check(link("data-ps-external='mailto:team@example.org'"), new ReaderLink(null, "", "mailto:team@example.org"));
        check(link("data-ps-external='https://example.org/étape'"),
                new ReaderLink(null, "", "https://example.org/étape"));
        check(link("data-ps-external='https://example.org/report&#x202e;txt'"), null);
        check(link("data-ps-external='mailto:team&#x200b;@example.org'"), null);
        for (String unsupported : new String[]{"href='https://example.org/'", "data-ps-doc='../private.txt'",
                "data-ps-doc='C:/private'", "data-ps-external='file:///data/private'",
                "data-ps-external='https://user@example.org'", "data-ps-citation='../source'","href='#%xx'"}) {
            check(link(unsupported), null);
        }
    }

    private static ReaderLink link(String attributes) {
        return ReaderLink.from(Jsoup.parseBodyFragment("<a " + attributes + ">Link</a>").selectFirst("a"));
    }

    private static void check(ReaderLink actual, ReaderLink expected) {
        if (!java.util.Objects.equals(actual, expected)) throw new AssertionError(actual + " expected " + expected);
    }
}
