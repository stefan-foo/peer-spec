package app.peerspec.phone;

import java.util.Locale;
import org.jsoup.Jsoup;
import org.jsoup.nodes.DataNode;
import org.jsoup.nodes.Document;
import org.jsoup.nodes.Element;
import org.jsoup.parser.Parser;
import org.jsoup.safety.Cleaner;
import org.jsoup.safety.Safelist;

/** Builds a passive design document from the source already admitted by the PC. Never resolves URLs. */
final class HtmlDesign {
    static final int MAX_CHARS = 256 * 1024;
    private static final int MAX_ELEMENTS = 8192;
    private static final Safelist LAYOUT = new Safelist()
            .addTags("main", "header", "footer", "nav", "section", "article", "aside", "div", "span",
                    "h1", "h2", "h3", "h4", "h5", "h6", "p", "br", "hr", "strong", "b", "em", "i",
                    "small", "s", "u", "mark", "sub", "sup", "pre", "code", "blockquote", "figure",
                    "figcaption", "ul", "ol", "li", "dl", "dt", "dd", "table", "caption", "thead",
                    "tbody", "tfoot", "tr", "td", "th", "a", "label", "time")
            .addAttributes(":all", "class", "id", "style", "dir", "lang")
            .addAttributes("td", "colspan", "rowspan").addAttributes("th", "colspan", "rowspan");

    static boolean isDesign(String path) {
        if (path == null) return false;
        String lower = path.toLowerCase(Locale.ROOT);
        return lower.endsWith(".html") || lower.endsWith(".htm");
    }

    static String preview(String source) {
        if (source.length() > MAX_CHARS) throw new IllegalArgumentException("This design is too large to preview.");
        Document original = Jsoup.parse(source, "", Parser.htmlParser().setMaxDepth(128));
        if (original.getAllElements().size() > MAX_ELEMENTS) {
            throw new IllegalArgumentException("This design is too complex to preview.");
        }
        // Remove complete interactive/foreign subtrees, including fallback markup inside them.
        original.select("script, iframe, frame, object, embed, template, noscript, form, svg, math, audio, video").remove();
        Document clean = new Cleaner(LAYOUT).clean(original);
        clean.outputSettings().prettyPrint(false);
        clean.head().appendElement("meta").attr("name", "viewport")
                .attr("content", "width=device-width, initial-scale=1");
        for (Element sheet : original.select("style")) {
            String css = sheet.data();
            // A raw-text element must never emit a markup delimiter into the serialized document.
            if (css.indexOf('<') < 0) clean.head().appendElement("style").appendChild(new DataNode(css));
        }
        return clean.outerHtml();
    }

    private HtmlDesign() {}
}
