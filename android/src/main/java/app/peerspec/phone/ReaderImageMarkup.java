package app.peerspec.phone;

import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/** Recognizes only the Markdown renderer's inventory image tags. No URL becomes a request. */
final class ReaderImageMarkup {
    static final int MAX_PREVIEWS = 8;
    private static final Pattern ASSET = Pattern.compile(
            "<img data-ps-asset=\"([^\"<>]*)\" data-ps-asset-spec=\"([^\"<>]*)\" "
                    + "data-ps-asset-revision=\"([0-9a-f]{64})\" alt=\"([^\"<>]*)\"(?: title=\"[^\"<>]*\")?>");
    private static final Pattern MISSING = Pattern.compile("<img alt=\"([^\"<>]*)\"(?: title=\"[^\"<>]*\")?>");
    record Asset(String marker, String path, String revision, String label) {}
    record Document(String html, List<Asset> assets) {}

    static Document prepare(String html, String spec) {
        List<Asset> assets = new ArrayList<>();
        String prefix = "PEERSPECIMAGE" + UUID.randomUUID() + "_";
        StringBuilder result = new StringBuilder(html.length());
        int cursor = 0;
        while (cursor < html.length()) {
            int start = html.indexOf('<', cursor);
            if (start < 0) break;
            result.append(html, cursor, start);
            if (html.startsWith("<!--", start)) {
                int end = html.indexOf("-->", start + 4);
                cursor = end < 0 ? html.length() : end + 3;
                continue;
            }
            int end = tagEnd(html, start);
            if (end < 0) {
                cursor = start;
                break;
            }
            boolean image = html.regionMatches(true, start, "<img", 0, 4) && start + 4 <= end
                    && (Character.isWhitespace(html.charAt(start + 4)) || html.charAt(start + 4) == '>'
                        || html.charAt(start + 4) == '/');
            if (!image) {
                result.append(html, start, end + 1);
            } else {
                String tag = html.substring(start, end + 1);
                Matcher ref = ASSET.matcher(tag);
                if (ref.matches()) {
                    String path = unescape(ref.group(1));
                    if (spec.equals(unescape(ref.group(2))) && ReaderImageData.localImagePath(path)
                            && assets.size() < MAX_PREVIEWS) {
                        String marker = prefix + assets.size() + "_";
                        assets.add(new Asset(marker, path, ref.group(3), label(unescape(ref.group(4)))));
                        result.append(marker);
                    } else {
                        fallback(result, ref.group(4));
                    }
                } else {
                    Matcher missing = MISSING.matcher(tag);
                    fallback(result, missing.matches() ? missing.group(1) : "");
                }
            }
            cursor = end + 1;
        }
        result.append(html, cursor, html.length());
        return new Document(result.toString(), assets);
    }

    private static int tagEnd(String html, int start) {
        char quote = 0;
        for (int i = start + 1; i < html.length(); i++) {
            char c = html.charAt(i);
            if (quote != 0) {
                if (quote == c) quote = 0;
            } else if (c == '\'' || c == '"') {
                quote = c;
            } else if (c == '>') return i;
        }
        return -1;
    }

    private static String label(String alt) {
        String compact = alt.replaceAll("\\s+", " ").trim();
        if (compact.length() > 256) {
            int end = Character.isHighSurrogate(compact.charAt(254)) ? 254 : 255;
            return compact.substring(0, end) + "…";
        }
        return compact.isEmpty() ? "Image" : compact;
    }

    private static void fallback(StringBuilder result, String escapedAlt) {
        result.append(escapedAlt.isEmpty() ? "Image unavailable" : escapedAlt + " (image unavailable)");
    }

    private static String unescape(String text) {
        // The core escapes these five characters, once, including '&' first.
        return text.replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<")
                .replace("&gt;", ">").replace("&amp;", "&");
    }
}
