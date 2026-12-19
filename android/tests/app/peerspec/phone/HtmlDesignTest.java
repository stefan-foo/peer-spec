package app.peerspec.phone;

import org.jsoup.Jsoup;
import org.jsoup.nodes.Document;

public final class HtmlDesignTest {
    public static void main(String[] args) {
        String input = "<style>.card { display: grid }</style><main class=card><table><tr><td>Review</td></tr></table>"
                + "<a href='https://example.invalid/' onclick='ignored()'>Details</a>"
                + "<img src='https://example.invalid/asset'><script>ignored()</script>"
                + "<form><p>private form</p></form><iframe srcdoc='child'></iframe>"
                + "<link rel=stylesheet href='https://example.invalid/style'></main>";
        Document preview = Jsoup.parse(HtmlDesign.preview(input));
        if (!preview.select("script, img, form, iframe, link, [href], [src], [onclick]").isEmpty()
                || preview.text().contains("private form") || preview.outerHtml().contains("example.invalid")) {
            throw new AssertionError("An external reference or interactive element survived.");
        }
        if (!"Review".equals(preview.select("main.card td").text()) || !"Details".equals(preview.select("a").text())
                || !preview.select("style").first().data().contains("display: grid")) {
            throw new AssertionError("The static layout was lost.");
        }
        try {
            HtmlDesign.preview("x".repeat(HtmlDesign.MAX_CHARS + 1));
            throw new AssertionError("Oversized HTML was accepted.");
        } catch (IllegalArgumentException expected) {
            // The original source is still available in the native reader.
        }
    }
}
