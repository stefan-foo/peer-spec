package app.peerspec.phone;

import org.jsoup.nodes.Element;

import java.net.URI;
import java.net.URISyntaxException;
import java.nio.charset.StandardCharsets;

/** References emitted by the PC reader. Only a document request on the current specification or
 * an explicit external-address preview can result from following one. */
record ReaderLink(String document, String fragment, String external) {
    static ReaderLink from(Element anchor) {
        if (anchor.hasAttr("data-ps-doc")) {
            String path = anchor.attr("data-ps-doc");
            if (!ReaderImageData.relativePath(path)) return null;
            return new ReaderLink(path, anchor.attr("data-ps-doc-fragment"), null);
        }
        try {
            if (anchor.hasAttr("data-ps-external")) {
                String address = anchor.attr("data-ps-external");
                // The preview must not hide or reorder characters in the address copied to the clipboard.
                if (address.getBytes(StandardCharsets.UTF_8).length > 2048
                        || address.codePoints().anyMatch(c -> Character.getType(c) == Character.FORMAT)) return null;
                URI uri = new URI(address);
                boolean web = "https".equalsIgnoreCase(uri.getScheme()) || "http".equalsIgnoreCase(uri.getScheme());
                boolean mail = "mailto".equalsIgnoreCase(uri.getScheme()) && uri.isOpaque()
                        && !uri.getRawSchemeSpecificPart().startsWith("?");
                if (mail || (web && uri.getHost() != null && uri.getRawUserInfo() == null)) {
                    return new ReaderLink(null, "", address);
                }
            } else if (anchor.attr("href").startsWith("#")) {
                String fragment = new URI(anchor.attr("href")).getFragment();
                if (fragment != null && !fragment.isEmpty()) return new ReaderLink(null, fragment, null);
            }
        } catch (URISyntaxException invalid) {
            // Preserve the visible words as ordinary selectable text.
        }
        return null;
    }
}
